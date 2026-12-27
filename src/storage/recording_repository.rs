use std::fs;
use std::path::{Path, PathBuf};

use crate::models::{
    MAX_RECORDED_CLIPS, RecordedClip, validate_recorded_clip, validate_recording_id,
};
use crate::storage::{
    StorageError, read_json_bounded, resolve_default_config_dir, write_json_atomically,
};

/// Subdirectory holding persisted 1:1 recorded input clips under `~/.config/clickforge/`.
pub const RECORDINGS_SUBDIR_NAME: &str = "recordings";

/// Maximum JSON file size accepted when loading a recorded clip from disk (16 MiB).
pub const MAX_RECORDING_FILE_BYTES: u64 = 16 * 1024 * 1024;

/// Atomic filesystem repository for ClickForge 1:1 mouse and keyboard recordings.
#[derive(Debug, Clone)]
pub struct RecordingRepository {
    recordings_dir: PathBuf,
}

impl RecordingRepository {
    /// Opens the default recordings directory at `~/.config/clickforge/recordings/`.
    pub fn new_default() -> Result<Self, StorageError> {
        let default_directory = resolve_default_config_dir()?;
        Self::new_with_base_dir(default_directory)
    }

    /// Opens or initializes a recordings repository rooted inside `base_directory`.
    pub fn new_with_base_dir(base_directory: PathBuf) -> Result<Self, StorageError> {
        let recordings_dir = base_directory.join(RECORDINGS_SUBDIR_NAME);
        fs::create_dir_all(&recordings_dir).map_err(|source| StorageError::IoFailed {
            path: recordings_dir.clone(),
            source,
        })?;
        Ok(Self { recordings_dir })
    }

    /// Returns the path to the recordings directory.
    pub fn recordings_directory(&self) -> &Path {
        &self.recordings_dir
    }

    /// Loads all persisted recorded clips sorted deterministically by name and ID.
    pub fn load_all(&self) -> Result<Vec<RecordedClip>, StorageError> {
        if !self.recordings_dir.exists() {
            return Ok(Vec::new());
        }
        let entries =
            fs::read_dir(&self.recordings_dir).map_err(|source| StorageError::IoFailed {
                path: self.recordings_dir.clone(),
                source,
            })?;
        let mut clips = Vec::new();
        for entry_result in entries {
            let entry = entry_result.map_err(|source| StorageError::IoFailed {
                path: self.recordings_dir.clone(),
                source,
            })?;
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
                continue;
            }
            let file_stem = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default();
            if file_stem.starts_with('.') {
                continue;
            }
            let clip: RecordedClip = read_json_bounded(&path, MAX_RECORDING_FILE_BYTES)?;
            clips.push(clip);
        }
        clips.sort_by(|left, right| left.name.cmp(&right.name).then(left.id.cmp(&right.id)));
        if clips.len() > MAX_RECORDED_CLIPS {
            clips.truncate(MAX_RECORDED_CLIPS);
        }
        Ok(clips)
    }

    /// Validates and atomically persists a single recorded clip, returning the updated list.
    pub fn upsert(&self, clip: &RecordedClip) -> Result<Vec<RecordedClip>, StorageError> {
        validate_recorded_clip(clip).map_err(|reason| StorageError::InvalidRecording { reason })?;
        let mut existing = self.load_all()?;
        let is_replacing = existing.iter().any(|entry| entry.id == clip.id);
        if !is_replacing && existing.len() >= MAX_RECORDED_CLIPS {
            return Err(StorageError::InvalidRecording {
                reason: format!(
                    "Cannot save recording '{}': library limit of {MAX_RECORDED_CLIPS} reached.",
                    clip.name
                ),
            });
        }
        fs::create_dir_all(&self.recordings_dir).map_err(|source| StorageError::IoFailed {
            path: self.recordings_dir.clone(),
            source,
        })?;
        let target_path = self.clip_file_path(&clip.id);
        write_json_atomically(&target_path, clip)?;
        if let Some(slot) = existing.iter_mut().find(|entry| entry.id == clip.id) {
            *slot = clip.clone();
        } else {
            existing.push(clip.clone());
        }
        existing.sort_by(|left, right| left.name.cmp(&right.name).then(left.id.cmp(&right.id)));
        Ok(existing)
    }

    /// Deletes a persisted recording clip by identifier and returns the updated list.
    pub fn delete(&self, recording_id: &str) -> Result<Vec<RecordedClip>, StorageError> {
        validate_recording_id(recording_id)
            .map_err(|reason| StorageError::InvalidRecording { reason })?;
        let target_path = self.clip_file_path(recording_id);
        if target_path.exists() {
            fs::remove_file(&target_path).map_err(|source| StorageError::IoFailed {
                path: target_path,
                source,
            })?;
        }
        self.load_all()
    }

    fn clip_file_path(&self, recording_id: &str) -> PathBuf {
        self.recordings_dir.join(format!("{recording_id}.json"))
    }
}

#[cfg(test)]
mod tests {
    use clickforge_sdk::{KeyCode, MouseButton, RecordedInputAction, RecordedInputEvent};

    use super::*;
    use crate::models::ScriptDocument;

    #[test]
    fn recording_repository_persists_and_deletes_clips_atomically()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp_dir = std::env::temp_dir().join(format!(
            "clickforge-recordings-test-{}-{}",
            ScriptDocument::current_unix_timestamp_ms(),
            rand::random::<u32>()
        ));
        let repo = RecordingRepository::new_with_base_dir(temp_dir.clone())?;
        assert!(repo.load_all()?.is_empty());

        let clip = RecordedClip::from_events(
            "Shop Sequence",
            "Shift click buy button",
            vec![
                RecordedInputEvent {
                    at_us: 0,
                    action: RecordedInputAction::KeyDown {
                        key_code: KeyCode::LeftShift,
                    },
                },
                RecordedInputEvent {
                    at_us: 20_000,
                    action: RecordedInputAction::MouseDown {
                        mouse_button: MouseButton::Left,
                    },
                },
                RecordedInputEvent {
                    at_us: 35_000,
                    action: RecordedInputAction::MouseUp {
                        mouse_button: MouseButton::Left,
                    },
                },
                RecordedInputEvent {
                    at_us: 50_000,
                    action: RecordedInputAction::KeyUp {
                        key_code: KeyCode::LeftShift,
                    },
                },
            ],
        );

        let after_save = repo.upsert(&clip)?;
        assert_eq!(after_save.len(), 1);
        assert_eq!(repo.load_all()?, after_save);

        let after_delete = repo.delete(&clip.id)?;
        assert!(after_delete.is_empty());
        let _ = fs::remove_dir_all(&temp_dir);
        Ok(())
    }
}
