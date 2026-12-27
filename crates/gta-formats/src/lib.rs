//! Low-level GTA V (RAGE, gen8 / "legacy") file format support for ped clothing.
//!
//! Every parser in this crate works on untrusted input: all reads are bounds
//! checked, element counts are capped, and decompression output is limited to
//! the size declared in the resource header. Nothing here panics on bad data.
//!
//! Supported today:
//! * [`naming`]  – parsing and canonical formatting of clothing stream file names
//! * [`rsc7`]    – RSC7 resource container header, page flags, decompression
//! * [`ytd`]     – texture dictionary reading (texture list, formats, mip levels)
//! * [`fxmanifest`] – tolerant reader for `fxmanifest.lua` / `__resource.lua`
//!
//! * [`meta`] / [`ymt`] – binary meta resources and `CPedVariationInfo` editing (binary and XML)
//!
//! * [`ytd_write`] – texture dictionary reading with pixel data and writing
//!
//! Not yet supported (explicitly): YDD geometry, YLD cloth data.

pub mod fxmanifest;
pub mod meta;
pub mod naming;
pub mod rsc7;
pub mod texture_format;
pub mod ymt;
pub mod ymt_schema;
mod ymt_xml;
pub mod ytd;
pub mod ytd_write;

pub use texture_format::TextureFormat;
