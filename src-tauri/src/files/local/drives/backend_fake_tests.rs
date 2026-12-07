use std::sync::Mutex;

use super::*;

#[derive(Default)]
pub struct FakeBackend {
    pub drives: Mutex<Vec<Drive>>,
    pub calls: Mutex<Vec<String>>,
    pub mount_result: Mutex<Option<Result<String, DriveError>>>,
    pub release_result: Mutex<Option<Result<bool, DriveError>>>,
    pub list_count: Mutex<usize>,
    /// The password a locked drive takes; set, the backend unlocks with a password.
    pub password: Mutex<Option<String>>,
    /// Every password `unlock` was given, apart from `calls`, which tests print.
    pub unlocked_with: Mutex<Vec<String>>,
}

impl FakeBackend {
    pub fn with(drives: Vec<Drive>) -> Self {
        Self {
            drives: Mutex::new(drives),
            ..Self::default()
        }
    }

    pub fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

impl DriveBackend for FakeBackend {
    fn list(&self) -> Result<Vec<Drive>, DriveError> {
        *self.list_count.lock().unwrap() += 1;
        Ok(self.drives.lock().unwrap().clone())
    }

    fn mount(&self, id: &str) -> Result<String, DriveError> {
        self.calls.lock().unwrap().push(format!("mount {id}"));
        self.mount_result
            .lock()
            .unwrap()
            .clone()
            .unwrap_or_else(|| Ok(format!("/run/media/test/{id}")))
    }

    fn unlock(&self, id: &str, secret: &DriveSecret) -> Result<String, DriveError> {
        self.calls.lock().unwrap().push(format!("unlock {id}"));
        self.unlocked_with
            .lock()
            .unwrap()
            .push(secret.expose().to_owned());
        match self.password.lock().unwrap().as_deref() {
            Some(password) if password == secret.expose() => Ok(format!("/run/media/test/{id}")),
            _ => Err(DriveError::UnlockFailed("wrong passphrase".to_owned())),
        }
    }

    fn unlock_mode(&self) -> UnlockMode {
        if self.password.lock().unwrap().is_some() {
            UnlockMode::Passphrase
        } else {
            UnlockMode::None
        }
    }

    fn release(&self, id: &str) -> Result<bool, DriveError> {
        self.calls.lock().unwrap().push(format!("release {id}"));
        self.release_result
            .lock()
            .unwrap()
            .clone()
            .unwrap_or(Ok(true))
    }
}
