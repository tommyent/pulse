//! The break screen: what covers every display during a break.
#![allow(dead_code, reason = "nothing calls it until the break controller is plugged into the app")]

mod backdrops;
#[cfg(test)]
mod pictures;
mod raster;
mod tricks;
