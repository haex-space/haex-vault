//! The environment a process of the dev shell leaves behind.

/// Prevents host WebKit children from inheriting the devShell's Nix libraries.
/// The bridge selects either the host or Nix interpreter with its matching libc
/// and runtime paths. Those paths resolve this process's libraries before main;
/// clearing the environment here protects subsequently spawned host processes.
pub(crate) fn clear_inherited_nix_library_path() {
    if option_env!("HAEX_NIX_DEVSHELL_LINKER").is_some() {
        std::env::remove_var("LD_LIBRARY_PATH");
    }
}
