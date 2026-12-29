//! Everything we ask the phone for. `MainActivity.java` answers.

/// How far shizuku is. Only it can write the settings file.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Shizuku {
    Missing,
    /// installed, but it has to be started again after every reboot
    Stopped,
    /// runs, but we were not let in yet
    Ask,
    /// the user said no for good, only shizuku itself can change that
    Denied,
    Ready,
}

#[derive(Clone, PartialEq, Debug)]
pub struct State {
    /// version of the installed roblox
    pub roblox: Option<String>,
    pub shizuku: Shizuku,
    /// pixels at the top and bottom that belong to the system bars
    pub bars: (f32, f32),
    /// how writing the settings went, told once
    pub written: Option<Result<(), String>>,
}

impl State {
    /// One answer per line: roblox, shizuku, both bars, result.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub fn parse(text: &str) -> Self {
        let mut lines = text.splitn(5, '\n');
        let mut next = || lines.next().unwrap_or_default();
        Self {
            roblox: Some(next()).filter(|v| !v.is_empty()).map(str::to_string),
            shizuku: match next() {
                "stopped" => Shizuku::Stopped,
                "ask" => Shizuku::Ask,
                "denied" => Shizuku::Denied,
                "ready" => Shizuku::Ready,
                _ => Shizuku::Missing,
            },
            bars: (next().parse().unwrap_or(0.0), next().parse().unwrap_or(0.0)),
            written: match next() {
                "" => None,
                "ok" => Some(Ok(())),
                error => Some(Err(error.to_string())),
            },
        }
    }
}

#[cfg(target_os = "android")]
pub use real::Phone;

#[cfg(target_os = "android")]
mod real {
    use android_activity::AndroidApp;
    use jni::objects::{JObject, JString, JValue};
    use jni::{JNIEnv, JavaVM};

    use super::State;

    pub struct Phone(pub AndroidApp);

    impl Phone {
        /// Runs something on the activity, which lives as long as we do.
        fn with<T>(
            &self,
            f: impl FnOnce(&mut JNIEnv, &JObject) -> jni::errors::Result<T>,
        ) -> Result<T, String> {
            let vm = unsafe { JavaVM::from_raw(self.0.vm_as_ptr().cast()) }
                .map_err(|e| e.to_string())?;
            let mut env = vm.attach_current_thread().map_err(|e| e.to_string())?;
            let activity = unsafe { JObject::from_raw(self.0.activity_as_ptr().cast()) };
            f(&mut env, &activity).map_err(|e| {
                // shows up in logcat, and must be gone before the next call
                let _ = env.exception_describe();
                let _ = env.exception_clear();
                e.to_string()
            })
        }

        fn call(&self, name: &str) -> Result<(), String> {
            self.with(|env, it| env.call_method(it, name, "()V", &[]).map(|_| ()))
        }

        pub fn state(&self) -> Result<State, String> {
            self.with(|env, it| {
                let text = env.call_method(it, "state", "()Ljava/lang/String;", &[])?.l()?;
                let text: String = env.get_string(&JString::from(text))?.into();
                Ok(State::parse(&text))
            })
        }

        pub fn flags(&self) -> Option<String> {
            std::fs::read_to_string(crate::flags::FILE).ok()
        }

        /// Hands the file to shizuku, the result comes with a later state.
        pub fn write_flags(&self, text: &str) -> Result<(), String> {
            self.with(|env, it| {
                let text = JObject::from(env.new_string(text)?);
                env.call_method(it, "writeFlags", "(Ljava/lang/String;)V", &[JValue::Object(&text)])
                    .map(|_| ())
            })
        }

        pub fn play(&self) -> Result<(), String> {
            self.call("play")
        }

        /// Back to whatever was open before, we stay ready behind it.
        pub fn leave(&self) -> Result<(), String> {
            self.call("leave")
        }

        /// Whatever helps with shizuku right now: its page, itself or its question.
        pub fn fix_shizuku(&self) -> Result<(), String> {
            self.call("fixShizuku")
        }

        pub fn settings_file(&self) -> Option<std::path::PathBuf> {
            self.0.internal_data_path().map(|d| d.join("settings.json"))
        }
    }
}

/// A pretend phone, `CHEESE_SHIZUKU` says how far its shizuku is.
#[cfg(not(target_os = "android"))]
#[derive(Default)]
pub struct Phone {
    flags: std::cell::RefCell<Option<String>>,
    written: std::cell::Cell<bool>,
}

#[cfg(not(target_os = "android"))]
impl Phone {
    pub fn state(&self) -> Result<State, String> {
        let shizuku = std::env::var("CHEESE_SHIZUKU").unwrap_or("ready".into());
        let result = if self.written.take() { "ok" } else { "" };
        Ok(State::parse(&format!("2.750.2046\n{shizuku}\n40\n24\n{result}")))
    }

    pub fn flags(&self) -> Option<String> {
        self.flags.borrow().clone()
    }

    pub fn write_flags(&self, text: &str) -> Result<(), String> {
        *self.flags.borrow_mut() = Some(text.to_string());
        self.written.set(true);
        Ok(())
    }

    pub fn play(&self) -> Result<(), String> {
        Ok(())
    }

    pub fn leave(&self) -> Result<(), String> {
        Ok(())
    }

    pub fn fix_shizuku(&self) -> Result<(), String> {
        Ok(())
    }

    pub fn settings_file(&self) -> Option<std::path::PathBuf> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_are_understood() {
        let s = State::parse("2.750.2046\nready\n96\n63\n");
        assert_eq!(s.roblox.as_deref(), Some("2.750.2046"));
        assert_eq!((s.shizuku, s.bars, s.written), (Shizuku::Ready, (96.0, 63.0), None));
        let s = State::parse("\nstopped\n0\n0\nno room\nleft");
        assert_eq!((s.roblox, s.shizuku), (None, Shizuku::Stopped));
        assert_eq!(s.written, Some(Err("no room\nleft".into())));
        assert_eq!(State::parse("1\nask\n0\n0\nok").written, Some(Ok(())));
        assert_eq!(State::parse("").shizuku, Shizuku::Missing);
    }
}
