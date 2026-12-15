//! The demo task used by the proof of concept, its tests and the demo binary.
//!
//! The task itself is ordinary data. The playbook (what each mock agent
//! "writes") is mock behavior.

use super::{MockAction, MockPlaybook};
use continuum_core::{AcceptanceCriterion, Subtask, TaskSpec};
use std::path::Path;

pub const S1_VALIDATION_MODULE: &str = "s1-validation-module";
pub const S2_WIRE_REGISTRATION: &str = "s2-wire-registration";
pub const S3_UNIT_TESTS: &str = "s3-unit-tests";
pub const S4_CHANGELOG: &str = "s4-changelog";
pub const S5_FINAL_CHECK: &str = "s5-final-check";

pub const ALL_SUBTASKS: [&str; 5] = [
    S1_VALIDATION_MODULE,
    S2_WIRE_REGISTRATION,
    S3_UNIT_TESTS,
    S4_CHANGELOG,
    S5_FINAL_CHECK,
];

pub fn task_spec() -> TaskSpec {
    let subtask = |id: &str, title: &str| Subtask {
        id: id.into(),
        title: title.into(),
        idempotent: true,
    };
    TaskSpec {
        objective: "Add email validation to the user registration flow".into(),
        acceptance_criteria: vec![
            AcceptanceCriterion::FileContains {
                path: "src/validation.rs".into(),
                needle: "pub fn validate_email".into(),
            },
            AcceptanceCriterion::FileContains {
                path: "src/registration.rs".into(),
                needle: "validate_email(".into(),
            },
            AcceptanceCriterion::FileExists {
                path: "tests/validation_tests.rs".into(),
            },
            AcceptanceCriterion::FileContains {
                path: "CHANGELOG.md".into(),
                needle: "email validation".into(),
            },
            AcceptanceCriterion::AllSubtasksCompleted,
        ],
        constraints: vec![
            "Do not add new third-party dependencies".into(),
            "Keep the public `register` signature unchanged".into(),
        ],
        subtasks: vec![
            subtask(
                S1_VALIDATION_MODULE,
                "Create a dependency-free email validation module",
            ),
            subtask(
                S2_WIRE_REGISTRATION,
                "Call the validator from user registration",
            ),
            subtask(S3_UNIT_TESTS, "Add unit tests and run them"),
            subtask(S4_CHANGELOG, "Document the change in CHANGELOG.md"),
            subtask(S5_FINAL_CHECK, "Run the full test suite as a final check"),
        ],
        preferred_agents: vec![],
        models: Default::default(),
    }
}

/// Files that exist before any agent starts: the user's project.
pub fn seed_workspace(root: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(root.join("src"))?;
    std::fs::write(
        root.join("src/registration.rs"),
        "pub struct User { pub email: String }\n\n\
         pub fn register(email: &str) -> Result<User, String> {\n    \
         Ok(User { email: email.to_owned() })\n}\n",
    )?;
    std::fs::write(
        root.join("README.md"),
        "# Example service (demo workspace)\n",
    )?;
    Ok(())
}

fn write(path: &str, contents: &str) -> MockAction {
    MockAction::Write {
        path: path.into(),
        contents: contents.into(),
    }
}

fn cargo_test() -> MockAction {
    MockAction::Command {
        program: "cargo".into(),
        args: vec!["test".into()],
        requires_approval: true,
        external_side_effect: false,
        exit_code: 0,
        output: "simulated: test result: ok".into(),
    }
}

pub fn playbook() -> MockPlaybook {
    MockPlaybook::new()
        .step(
            S1_VALIDATION_MODULE,
            vec![
                write(
                    "src/validation.rs",
                    "/// Validates an email address without external dependencies.\n\
                     pub fn validate_email(input: &str) -> Result<(), String> {\n    \
                     let (local, domain) = input.split_once('@').ok_or(\"missing @\")?;\n    \
                     if local.is_empty() || !domain.contains('.') {\n        \
                     return Err(\"invalid email\".into());\n    }\n    Ok(())\n}\n",
                ),
                MockAction::Decision(
                    "[MOCK] Use a dependency-free validator instead of adding the regex crate".into(),
                ),
            ],
        )
        .step(
            S2_WIRE_REGISTRATION,
            vec![write(
                "src/registration.rs",
                "use crate::validation::validate_email;\n\n\
                 pub struct User { pub email: String }\n\n\
                 pub fn register(email: &str) -> Result<User, String> {\n    \
                 validate_email(email)?;\n    Ok(User { email: email.to_owned() })\n}\n",
            )],
        )
        .step(
            S3_UNIT_TESTS,
            vec![
                write(
                    "tests/validation_tests.rs",
                    "#[test]\nfn rejects_missing_at() { assert!(validate_email(\"a.b\").is_err()); }\n\
                     #[test]\nfn accepts_simple_address() { assert!(validate_email(\"a@b.io\").is_ok()); }\n",
                ),
                cargo_test(),
                MockAction::Test {
                    suite: "validation_tests".into(),
                    passed: 2,
                    failed: 0,
                },
            ],
        )
        .step(
            S4_CHANGELOG,
            vec![write(
                "CHANGELOG.md",
                "# Changelog\n\n## Unreleased\n- Added email validation to user registration.\n",
            )],
        )
        .step(
            S5_FINAL_CHECK,
            vec![
                cargo_test(),
                MockAction::Test {
                    suite: "full suite".into(),
                    passed: 6,
                    failed: 0,
                },
            ],
        )
}
