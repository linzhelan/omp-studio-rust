//! Pure first-run guidance. A locally selected model or successful OMP
//! catalog lookup is never proof of a usable model connection.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Runtime {
    Detecting,
    Unavailable,
    Detected,
}

impl Runtime {
    pub fn observed(detecting: bool, found: bool, failed: bool) -> Self {
        if failed {
            Self::Unavailable
        } else if detecting || !found {
            Self::Detecting
        } else {
            Self::Detected
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Model {
    NoStudioDefault,
    SelectedNotTested,
    TestedThisRun,
    TestNotSuccessful,
}

impl Model {
    /// `test` is only a result already matched to the chosen key, project
    /// and runtime setting. This does not perform a model test or filesystem IO.
    pub fn observed(selection: &str, test: Option<bool>) -> Self {
        if selection.trim().is_empty() {
            Self::NoStudioDefault
        } else {
            match test {
                Some(true) => Self::TestedThisRun,
                Some(false) => Self::TestNotSuccessful,
                None => Self::SelectedNotTested,
            }
        }
    }
}

/// Historical sessions, including archived and tombstoned sessions, count as
/// experience. Existing workspaces never receive a forced first-run wizard.
pub fn show(dismissed: bool, prior_sessions: usize) -> bool {
    !dismissed && prior_sessions == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_first_run_guidance_unless_dismissed() {
        assert!(show(false, 0));
        assert!(!show(true, 0));
        assert!(!show(false, 1));
        assert!(!show(true, 42));
    }

    #[test]
    fn runtime_detection_is_not_a_stale_path() {
        assert_eq!(Runtime::observed(true, true, false), Runtime::Detecting);
        assert_eq!(Runtime::observed(false, false, false), Runtime::Detecting);
        assert_eq!(Runtime::observed(false, true, true), Runtime::Unavailable);
        assert_eq!(Runtime::observed(false, true, false), Runtime::Detected);
    }

    #[test]
    fn model_selection_is_not_connection_and_empty_never_tested() {
        assert_eq!(Model::observed("", Some(true)), Model::NoStudioDefault);
        assert_eq!(
            Model::observed("fixture/model", None),
            Model::SelectedNotTested
        );
        assert_eq!(
            Model::observed("fixture/model", Some(false)),
            Model::TestNotSuccessful
        );
        assert_eq!(
            Model::observed("fixture/model", Some(true)),
            Model::TestedThisRun
        );
    }
}
