//! The Mac's helper, `Trunk Recorder Pro Updater.app` in the app's `Contents/Helpers`: see the library. (Windows' is
//! `trunk-pro-launcher.exe`.)

fn main() -> std::process::ExitCode {
    trunk_pro_updater::main(std::env::args_os().skip(1))
}
