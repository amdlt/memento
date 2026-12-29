#[cfg(soniqo_swift_linked)]
mod macos;
#[cfg(soniqo_swift_linked)]
pub(crate) use macos::*;

#[cfg(not(soniqo_swift_linked))]
mod unsupported;
#[cfg(not(soniqo_swift_linked))]
pub(crate) use unsupported::*;
