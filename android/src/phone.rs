//! Everything we ask the phone for. `MainActivity.java` answers.

/// How far shizuku is. Only it can write the settings file.
#[derive(serde::Deserialize, Clone, Copy, Default, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Shizuku {
    #[default]
    Missing,
    /// installed, but it has to be started again after every reboot
    Stopped,
    /// runs, but we were not let in yet
    Ask,
    /// the user said no for good, only shizuku itself can change that
    Denied,
    Ready,
}

/// Where the installing of roblox is.
#[derive(serde::Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Step {
    Downloading,
    Checking,
    Installing,
}

/// What `MainActivity.state` tells, as json.
#[derive(serde::Deserialize, Clone, Default, PartialEq, Debug)]
#[serde(default)]
pub struct State {
    /// version of the installed roblox
    pub roblox: Option<String>,
    pub shizuku: Shizuku,
    /// the processor its apps are best made for
    pub abi: String,
    /// pixels at the top and bottom that belong to the system bars
    pub top: f32,
    pub bottom: f32,
    /// how writing the settings went, told once. "ok" or the reason
    pub written: Option<String>,
    pub step: Option<Step>,
    pub percent: u8,
    /// how installing went, told once. "ok" or the reason
    pub installed: Option<String>,
}

#[cfg(target_os = "android")]
pub use real::Phone;

#[cfg(target_os = "android")]
mod real {
    use android_activity::AndroidApp;
    use jni::objects::{JObject, JString, JValue};
    use jni::{JNIEnv, JavaVM};

    use super::State;
    use crate::store::Answer;

    #[derive(Clone)]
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

        fn tell(&self, name: &str, what: &str) -> Result<(), String> {
            self.with(|env, it| {
                let what = JObject::from(env.new_string(what)?);
                env.call_method(it, name, "(Ljava/lang/String;)V", &[JValue::Object(&what)])
                    .map(|_| ())
            })
        }

        pub fn state(&self) -> Result<State, String> {
            let text = self.with(|env, it| {
                let text = env.call_method(it, "state", "()Ljava/lang/String;", &[])?.l()?;
                Ok(String::from(env.get_string(&JString::from(text))?))
            })?;
            serde_json::from_str(&text).map_err(|e| e.to_string())
        }

        /// Something that loads a page, for a thread that may wait for it.
        pub fn fetcher(&self) -> impl Fn(&str, &str) -> Answer + Send + 'static {
            let phone = self.clone();
            move |url, headers| {
                // status in the first line, or nothing and the reason
                let text = phone.with(|env, it| {
                    let url = JObject::from(env.new_string(url)?);
                    let headers = JObject::from(env.new_string(headers)?);
                    let text = env
                        .call_method(
                            it,
                            "get",
                            "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;",
                            &[JValue::Object(&url), JValue::Object(&headers)],
                        )?
                        .l()?;
                    Ok(String::from(env.get_string(&JString::from(text))?))
                })?;
                let (status, body) = text.split_once('\n').unwrap_or_default();
                match status.parse() {
                    Ok(status) => Ok((status, body.to_string())),
                    Err(_) => Err(body.to_string()),
                }
            }
        }

        pub fn flags(&self) -> Option<String> {
            std::fs::read_to_string(crate::flags::FILE).ok()
        }

        /// Hands the file to shizuku, the result comes with a later state.
        pub fn write_flags(&self, text: &str) -> Result<(), String> {
            self.tell("writeFlags", text)
        }

        pub fn play(&self) -> Result<(), String> {
            self.call("play")
        }

        /// Whatever helps with shizuku right now: its page, itself or its question.
        pub fn fix_shizuku(&self) -> Result<(), String> {
            self.call("fixShizuku")
        }

        /// Back to whatever was open before, we stay ready behind it.
        pub fn leave(&self) -> Result<(), String> {
            self.call("leave")
        }

        /// Downloads, checks and installs roblox. The states tell how it goes.
        pub fn install(&self, url: &str) -> Result<(), String> {
            self.tell("install", url)
        }

        /// The same for a new version of ourselves.
        pub fn install_self(&self, url: &str) -> Result<(), String> {
            self.tell("installSelf", url)
        }

        pub fn cancel_install(&self) -> Result<(), String> {
            self.call("cancelInstall")
        }

        pub fn settings_file(&self) -> Option<std::path::PathBuf> {
            self.0.internal_data_path().map(|d| d.join("settings.json"))
        }
    }
}

/// A pretend phone. `CHEESE_STATE` is what it answers, as json.
#[cfg(not(target_os = "android"))]
#[derive(Default)]
pub struct Phone {
    flags: std::cell::RefCell<Option<String>>,
    written: std::cell::Cell<bool>,
}

#[cfg(not(target_os = "android"))]
impl Phone {
    pub fn state(&self) -> Result<State, String> {
        let text = std::env::var("CHEESE_STATE")
            .unwrap_or(r#"{"roblox":"2.748.1527","shizuku":"ready","top":40,"bottom":24}"#.into());
        let mut state: State = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        state.written = self.written.take().then(|| "ok".into());
        Ok(state)
    }

    pub fn fetcher(&self) -> impl Fn(&str, &str) -> crate::store::Answer + Send + 'static {
        |url, _| {
            let file = r#"{"vername":"2.750.2046","filesize":154656406,
                "malware":{"rank":"TRUSTED"},"path":"https://pool.apk.aptoide.com/x"}"#;
            match url.contains("aptoide") {
                true if url.contains("getMeta") => {
                    Ok((200, format!(r#"{{"data":{{"file":{file}}}}}"#)))
                }
                true => Ok((200, format!(r#"{{"list":[{{"id":1,"file":{file}}}]}}"#))),
                false => Err("no network".into()),
            }
        }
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

    pub fn fix_shizuku(&self) -> Result<(), String> {
        Ok(())
    }

    pub fn leave(&self) -> Result<(), String> {
        Ok(())
    }

    pub fn install(&self, _url: &str) -> Result<(), String> {
        Ok(())
    }

    pub fn install_self(&self, _url: &str) -> Result<(), String> {
        Ok(())
    }

    pub fn cancel_install(&self) -> Result<(), String> {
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
        let s: State = serde_json::from_str(
            r#"{"roblox":"2.750.2046","shizuku":"ready","top":96,"bottom":63,"percent":0}"#,
        )
        .unwrap();
        assert_eq!(s.roblox.as_deref(), Some("2.750.2046"));
        assert_eq!((s.shizuku, s.top, s.step), (Shizuku::Ready, 96.0, None));
        let s: State = serde_json::from_str(
            r#"{"shizuku":"stopped","step":"downloading","percent":40,"installed":"no room"}"#,
        )
        .unwrap();
        assert_eq!((s.roblox, s.shizuku), (None, Shizuku::Stopped));
        assert_eq!((s.step, s.percent), (Some(Step::Downloading), 40));
        assert_eq!(s.installed.as_deref(), Some("no room"));
    }
}
