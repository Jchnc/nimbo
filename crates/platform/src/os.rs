/// Operating system family the app is running on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Os {
    Windows,
    MacOs,
    /// Linux and any other Unix.
    Linux,
}

impl Os {
    /// The operating system this binary was compiled for.
    pub const fn current() -> Self {
        if cfg!(target_os = "windows") {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::MacOs
        } else {
            Self::Linux
        }
    }

    /// Whether the OS draws the window controls (macOS traffic lights).
    ///
    /// On other systems the app draws its own 46x44 controls.
    pub const fn uses_native_window_controls(self) -> bool {
        matches!(self, Self::MacOs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_macos_uses_native_controls() {
        assert!(Os::MacOs.uses_native_window_controls());
        assert!(!Os::Windows.uses_native_window_controls());
        assert!(!Os::Linux.uses_native_window_controls());
    }

    #[test]
    fn current_matches_target() {
        let expected = if cfg!(windows) {
            Os::Windows
        } else if cfg!(target_os = "macos") {
            Os::MacOs
        } else {
            Os::Linux
        };
        assert_eq!(Os::current(), expected);
    }
}
