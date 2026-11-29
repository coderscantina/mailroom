//! The checks of milestone 09: the HTML body against the embedded caniemail data, and the
//! links of a message against the network, which runs only when someone asks for it.

mod caniemail;
mod html;
mod links;

pub use html::{PASS_SCORE, html_check, html_check_version};
pub use links::{DnsFailure, LinkCheckSetup, LinkChecker, LinkLimits, LinkTarget, SystemResolver};
pub use reqwest::dns::{Addrs, Name, Resolve, Resolving};
