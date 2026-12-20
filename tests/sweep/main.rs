//! The sweep through the command line, with a temporary folder as the home. The engine finds
//! every place from `HOME`, so nothing of the owner's is read or changed, apart from the Finder
//! Trash in the one test that moves fixture files there and takes them out again.
#![cfg(target_os = "macos")]
mod board;
mod home;
mod quiet;
mod take;
