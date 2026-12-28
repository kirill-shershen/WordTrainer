use serde::{Serialize, Serializer};

/// An error with a text for the user. It does not implement `std::error::Error` on purpose,
/// so that `?` can turn any library error into it.
#[derive(Debug)]
pub struct Error(pub String);

pub type Result<T> = std::result::Result<T, Error>;

impl<E: std::error::Error> From<E> for Error {
    fn from(e: E) -> Self {
        Error(e.to_string())
    }
}

impl Serialize for Error {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(&self.0)
    }
}

pub fn err<T>(message: impl Into<String>) -> Result<T> {
    Err(Error(message.into()))
}
