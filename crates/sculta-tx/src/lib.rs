//! Generic Copy-on-Write (CoW) snapshot transaction engine.
//!
//! Conforms to `docs/00-suite-charter.md` §4.1 and §4.6.

use std::fmt;

use serde::{Deserialize, Serialize};

/// Copy-on-write state snapshot operations exposed via the `tx` MCP tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TxAction {
    /// Capture a named or anonymous snapshot of the active state.
    Checkpoint,
    /// Roll back to the latest or tagged checkpoint.
    Rollback,
    /// Revert the most recent mutation step.
    Undo,
    /// Clear active state back to the initial workspace.
    Reset,
}

impl TxAction {
    /// Returns the canonical lowercase action identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Checkpoint => "checkpoint",
            Self::Rollback => "rollback",
            Self::Undo => "undo",
            Self::Reset => "reset",
        }
    }
}

/// Errors produced by transaction stack operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TxError {
    /// Requested checkpoint tag was not found.
    UnknownCheckpoint(String),
    /// Undo stack is empty.
    NothingToUndo,
    /// No checkpoint exists to roll back to.
    NothingToRollback,
}

impl fmt::Display for TxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownCheckpoint(tag) => write!(f, "unknown checkpoint tag: `{tag}`"),
            Self::NothingToUndo => f.write_str("nothing to undo"),
            Self::NothingToRollback => f.write_str("no checkpoint available to roll back to"),
        }
    }
}

impl std::error::Error for TxError {}

/// Serialized status returned after executing a `tx` action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TxStatus {
    /// Executed transaction action.
    pub action: TxAction,
    /// Current state revision counter after the action.
    pub revision: u64,
    /// Number of retained checkpoints.
    pub checkpoints: usize,
    /// Number of entries on the undo stack.
    pub undo_depth: usize,
    /// Optional checkpoint tag associated with the operation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
}

#[derive(Debug, Clone)]
struct Checkpoint<S> {
    tag: Option<String>,
    state: S,
}

/// Generic copy-on-write state stack supporting atomic strict rollback,
/// named checkpoints, undo, and reset.
#[derive(Debug, Clone)]
pub struct TxStack<S: Clone> {
    initial: S,
    current: S,
    undo_stack: Vec<S>,
    checkpoints: Vec<Checkpoint<S>>,
    revision: u64,
}

impl<S: Clone> TxStack<S> {
    /// Creates a new transaction stack initialized to `initial`.
    #[must_use]
    pub fn new(initial: S) -> Self {
        Self {
            current: initial.clone(),
            initial,
            undo_stack: Vec::new(),
            checkpoints: Vec::new(),
            revision: 0,
        }
    }

    /// Borrows the current active state.
    #[must_use]
    pub const fn state(&self) -> &S {
        &self.current
    }

    /// Mutably borrows the current active state.
    #[must_use]
    pub const fn state_mut(&mut self) -> &mut S {
        &mut self.current
    }

    /// Returns the monotonic state revision counter.
    #[must_use]
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    /// Returns the current depth of the undo stack.
    #[must_use]
    pub fn undo_depth(&self) -> usize {
        self.undo_stack.len()
    }

    /// Returns the number of stored checkpoints.
    #[must_use]
    pub fn checkpoint_count(&self) -> usize {
        self.checkpoints.len()
    }

    /// Applies a fallible mutation `f` over the active state.
    ///
    /// When `strict == true`, any `Err` restores the pre-call state atomically
    /// without advancing `revision` or pushing onto the undo stack.
    /// When `strict == false`, mutations are retained even on `Err`.
    pub fn apply<T, E>(
        &mut self,
        strict: bool,
        f: impl FnOnce(&mut S) -> Result<T, E>,
    ) -> Result<T, E> {
        let pre_call = self.current.clone();
        match f(&mut self.current) {
            Ok(value) => {
                self.undo_stack.push(pre_call);
                self.revision += 1;
                Ok(value)
            }
            Err(err) => {
                if strict {
                    self.current = pre_call;
                } else {
                    self.undo_stack.push(pre_call);
                    self.revision += 1;
                }
                Err(err)
            }
        }
    }

    /// Pushes a checkpoint snapshot with an optional tag and returns total checkpoint count.
    pub fn checkpoint(&mut self, tag: Option<String>) -> usize {
        self.checkpoints.push(Checkpoint {
            tag,
            state: self.current.clone(),
        });
        self.checkpoints.len()
    }

    /// Rolls back to the latest checkpoint matching `tag` (or the latest checkpoint if `None`).
    ///
    /// Preserves the pre-rollback state on the undo stack and drops any checkpoints
    /// created after the target checkpoint.
    pub fn rollback(&mut self, tag: Option<&str>) -> Result<(), TxError> {
        let idx = match tag {
            Some(target) => self
                .checkpoints
                .iter()
                .rposition(|cp| cp.tag.as_deref() == Some(target))
                .ok_or_else(|| TxError::UnknownCheckpoint(target.to_string()))?,
            None => self
                .checkpoints
                .len()
                .checked_sub(1)
                .ok_or(TxError::NothingToRollback)?,
        };

        let restored = self.checkpoints[idx].state.clone();
        let prev = std::mem::replace(&mut self.current, restored);
        self.undo_stack.push(prev);
        self.checkpoints.truncate(idx + 1);
        self.revision += 1;
        Ok(())
    }

    /// Reverts the most recent mutation or rollback.
    pub fn undo(&mut self) -> Result<(), TxError> {
        let prev = self.undo_stack.pop().ok_or(TxError::NothingToUndo)?;
        self.current = prev;
        self.revision += 1;
        Ok(())
    }

    /// Resets the state back to the initial snapshot and clears undo/checkpoint history.
    pub fn reset(&mut self) {
        self.current = self.initial.clone();
        self.undo_stack.clear();
        self.checkpoints.clear();
        self.revision += 1;
    }

    /// Executes a `TxAction` and returns the resulting `TxStatus`.
    pub fn execute(&mut self, action: TxAction, tag: Option<String>) -> Result<TxStatus, TxError> {
        match action {
            TxAction::Checkpoint => {
                self.checkpoint(tag.clone());
            }
            TxAction::Rollback => {
                self.rollback(tag.as_deref())?;
            }
            TxAction::Undo => {
                self.undo()?;
            }
            TxAction::Reset => {
                self.reset();
            }
        }

        Ok(TxStatus {
            action,
            revision: self.revision,
            checkpoints: self.checkpoints.len(),
            undo_depth: self.undo_stack.len(),
            tag,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{TxAction, TxError, TxStack};

    #[test]
    fn action_names_match_protocol() {
        assert_eq!(TxAction::Checkpoint.as_str(), "checkpoint");
        assert_eq!(TxAction::Rollback.as_str(), "rollback");
        assert_eq!(TxAction::Undo.as_str(), "undo");
        assert_eq!(TxAction::Reset.as_str(), "reset");
    }

    #[test]
    fn strict_apply_rolls_back_on_error_and_non_strict_retains() {
        let mut stack = TxStack::new(String::from("v0"));

        let res: Result<(), &str> = stack.apply(true, |state| {
            *state = String::from("broken");
            Err("syntax error")
        });
        assert_eq!(res, Err("syntax error"));
        assert_eq!(stack.state(), "v0");
        assert_eq!(stack.revision(), 0);
        assert_eq!(stack.undo_depth(), 0);

        let res2: Result<(), &str> = stack.apply(false, |state| {
            *state = String::from("draft");
            Err("lint warning")
        });
        assert_eq!(res2, Err("lint warning"));
        assert_eq!(stack.state(), "draft");
        assert_eq!(stack.revision(), 1);
        assert_eq!(stack.undo_depth(), 1);

        assert!(stack.undo().is_ok());
        assert_eq!(stack.state(), "v0");
    }

    #[test]
    fn checkpoints_rollback_undo_and_reset() {
        let mut stack = TxStack::new(0_i32);
        let _: Result<(), ()> = stack.apply(true, |s| {
            *s = 1;
            Ok(())
        });
        assert_eq!(stack.checkpoint(Some(String::from("v1"))), 1);

        let _: Result<(), ()> = stack.apply(true, |s| {
            *s = 2;
            Ok(())
        });
        assert_eq!(stack.checkpoint(Some(String::from("v2"))), 2);

        let _: Result<(), ()> = stack.apply(true, |s| {
            *s = 3;
            Ok(())
        });
        assert_eq!(*stack.state(), 3);

        assert_eq!(
            stack.rollback(Some("missing")),
            Err(TxError::UnknownCheckpoint(String::from("missing")))
        );

        assert!(stack.rollback(Some("v1")).is_ok());
        assert_eq!(*stack.state(), 1);
        assert_eq!(stack.checkpoint_count(), 1);

        assert!(stack.undo().is_ok());
        assert_eq!(*stack.state(), 3);

        stack.reset();
        assert_eq!(*stack.state(), 0);
        assert_eq!(stack.undo_depth(), 0);
        assert_eq!(stack.checkpoint_count(), 0);
    }
}
