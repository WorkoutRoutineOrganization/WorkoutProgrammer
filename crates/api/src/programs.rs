//! Saved programs. Each keeps the settings it was made from and the work that
//! came out, so that it stays the same when the rules for choosing work change.

use std::fmt;

use rusqlite::{ErrorCode, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use workout_core::{Program, ProgramRequest};

use crate::database::{
    Database, MAX_NAME_LENGTH, clean_name, invalid_column, lookup_name, to_json,
};

/// A program to save.
#[derive(Debug, Clone, Deserialize)]
pub struct NewProgram {
    pub name: String,
    pub settings: ProgramRequest,
}

/// A new name for a saved program.
#[derive(Debug, Clone, Deserialize)]
pub struct Rename {
    pub name: String,
}

/// A saved program without its contents, for lists.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProgramSummary {
    pub id: i64,
    pub name: String,
    /// In UTC, such as `2026-12-24T19:02:30Z`.
    pub created_at: String,
}

/// A saved program. Its contents are the JSON that was saved, not today's types,
/// so that it can still be opened after those types change.
#[derive(Debug, Clone, Serialize)]
pub struct SavedProgram {
    #[serde(flatten)]
    pub summary: ProgramSummary,
    /// Those of the last block, if the program follows emerging strategies.
    pub settings: Box<RawValue>,
    pub program: Box<RawValue>,
}

#[derive(Debug)]
pub enum SaveError {
    BlankName,
    LongName,
    AlreadyExists { name: String },
    Database(rusqlite::Error),
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BlankName => write!(f, "The program needs a name."),
            Self::LongName => write!(f, "The name can have at most {MAX_NAME_LENGTH} characters."),
            Self::AlreadyExists { name } => {
                write!(
                    f,
                    "There is already a program called {name}. Pick another name."
                )
            }
            Self::Database(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for SaveError {}

impl From<rusqlite::Error> for SaveError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Database(error)
    }
}

impl Database {
    /// Saves `program`, which was generated from the settings in `new`.
    pub fn save_program(
        &self,
        new: &NewProgram,
        program: &Program,
    ) -> Result<SavedProgram, SaveError> {
        let name = valid_name(&new.name)?;
        let saved = self.connection().query_row(
            "INSERT INTO programs (name, lookup_name, settings, program)
             VALUES (?1, ?2, ?3, ?4)
             RETURNING id, name, created_at, settings, program",
            params![
                name,
                lookup_name(&name),
                to_json(&new.settings)?,
                to_json(program)?
            ],
            read_program,
        );
        saved.map_err(|error| name_taken(error, name))
    }

    /// Renames a saved program, if there is one with this id.
    pub fn rename_program(
        &self,
        id: i64,
        rename: &Rename,
    ) -> Result<Option<ProgramSummary>, SaveError> {
        let name = valid_name(&rename.name)?;
        let renamed = self
            .connection()
            .query_row(
                "UPDATE programs SET name = ?2, lookup_name = ?3 WHERE id = ?1
                 RETURNING id, name, created_at",
                params![id, name, lookup_name(&name)],
                read_summary,
            )
            .optional();
        renamed.map_err(|error| name_taken(error, name))
    }

    /// Deletes a saved program for good, but keeps its logged sets. Returns whether
    /// there was one with this id.
    pub fn delete_program(&self, id: i64) -> rusqlite::Result<bool> {
        let deleted = self
            .connection()
            .execute("DELETE FROM programs WHERE id = ?1", [id])?;
        Ok(deleted > 0)
    }

    /// Lists every saved program, newest first.
    pub fn programs(&self) -> rusqlite::Result<Vec<ProgramSummary>> {
        self.connection()
            .prepare_cached("SELECT id, name, created_at FROM programs ORDER BY id DESC")?
            .query_map([], read_summary)?
            .collect()
    }

    /// Opens a saved program, if there is one with this id.
    pub fn program(&self, id: i64) -> rusqlite::Result<Option<SavedProgram>> {
        self.connection()
            .prepare_cached(
                "SELECT id, name, created_at,
                        coalesce(
                            (SELECT settings FROM program_blocks
                             WHERE program_id = programs.id ORDER BY number DESC LIMIT 1),
                            settings
                        ),
                        program
                 FROM programs WHERE id = ?1",
            )?
            .query_row([id], read_program)
            .optional()
    }
}

fn valid_name(name: &str) -> Result<String, SaveError> {
    let name = clean_name(name);
    if name.is_empty() {
        return Err(SaveError::BlankName);
    }
    if name.chars().count() > MAX_NAME_LENGTH {
        return Err(SaveError::LongName);
    }
    Ok(name)
}

/// Explains an error from writing a program whose name may already be in use.
fn name_taken(error: rusqlite::Error, name: String) -> SaveError {
    if error.sqlite_error_code() == Some(ErrorCode::ConstraintViolation) {
        SaveError::AlreadyExists { name }
    } else {
        error.into()
    }
}

fn read_summary(row: &Row<'_>) -> rusqlite::Result<ProgramSummary> {
    Ok(ProgramSummary {
        id: row.get(0)?,
        name: row.get(1)?,
        created_at: row.get(2)?,
    })
}

fn read_program(row: &Row<'_>) -> rusqlite::Result<SavedProgram> {
    Ok(SavedProgram {
        summary: read_summary(row)?,
        settings: read_json(row, 3)?,
        program: read_json(row, 4)?,
    })
}

fn read_json(row: &Row<'_>, column: usize) -> rusqlite::Result<Box<RawValue>> {
    RawValue::from_string(row.get(column)?).map_err(|error| invalid_column(column, error))
}
