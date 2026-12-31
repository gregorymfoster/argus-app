//! What a DNG asks of a converter before any slider, which Lightroom always does and has no
//! switch for: the stops its camera counts on (BaselineExposure) and the lens corrections its
//! maker built the lens around (opcode list 3; a Leica Q's straight lines are bent without
//! them). Names, units and byte order are the DNG specification's.

use crate::lens::{Profile, Which};
use rawler::decoders::{FormatHint, WellKnownIFD};
use rawler::formats::tiff::{Value, IFD};
use rawler::rawsource::RawSource;
use rawler::tags::DngTag;

/// Nothing for a file that isn't a DNG.
#[derive(Default)]
pub struct Asks {
    pub exposure: Option<f32>,
    pub lens: Option<Profile>,
}

pub fn asks(file: &RawSource) -> Asks {
    let Ok(dng) = rawler::get_decoder(file) else {
        return Asks::default();
    };
    if !matches!(dng.format_hint(), FormatHint::DNG) {
        return Asks::default();
    }
    let ifd = |which| dng.ifd(which).ok().flatten();
    Asks {
        // 0 where the file says nothing, as the specification has it.
        exposure: ifd(WellKnownIFD::Root).map(|root| {
            // The profile inside the file may shift the camera's number.
            let stops = |tag| floats(&root, tag).first().copied().unwrap_or(0.0);
            stops(DngTag::BaselineExposure) + stops(DngTag::BaselineExposureOffset)
        }),
        lens: ifd(WellKnownIFD::Raw).and_then(|raw| {
            let (Value::Undefined(ops) | Value::Byte(ops)) =
                &raw.get_entry(DngTag::OpcodeList3)?.value
            else {
                return None;
            };
            lens(ops, reach(&raw))
        }),
    }
}

fn floats(ifd: &IFD, tag: DngTag) -> Vec<f32> {
    let Some(entry) = ifd.get_entry(tag) else {
        return Vec::new();
    };
    (0..entry.count() as usize)
        .filter_map(|i| entry.value.get_f32(i).ok().flatten())
        .filter(|v| v.is_finite())
        .collect()
}

/// The corner of the picture Argus shows (DefaultCropSize) as a share of the radius the
/// opcodes count in, to a corner of the sensor's image (ActiveArea).
fn reach(raw: &IFD) -> f32 {
    match (
        &floats(raw, DngTag::DefaultCropSize)[..],
        &floats(raw, DngTag::ActiveArea)[..],
    ) {
        ([w, h], [top, left, bottom, right]) if bottom > top && right > left => {
            (w.hypot(*h) / (right - left).hypot(bottom - top)).min(1.0)
        }
        _ => 1.0,
    }
}

const WARP_RECTILINEAR: u32 = 1;
const FIX_VIGNETTE_RADIAL: u32 = 3;
/// Knots a correction is sampled at, centre to corner.
const KNOTS: usize = 128;

/// The lens corrections in an opcode list. The optical centre is taken as the middle and the
/// tangential terms as zero, as makers write them for a lens they correct by design.
fn lens(mut list: &[u8], reach: f32) -> Option<Profile> {
    let sample = |f: &dyn Fn(f32) -> f32| -> Vec<f32> {
        let knots = (1..=KNOTS).map(|i| i as f32 / KNOTS as f32 * reach);
        knots.map(f).collect()
    };
    let flat = vec![1.0; KNOTS];
    let mut out = Profile {
        distortion: flat.clone(),
        vignetting: flat.clone(),
        ca_red: flat.clone(),
        ca_blue: flat,
        camera: Which::default(),
        built_in: true,
    };
    for _ in 0..take_u32(&mut list)? {
        let id = take_u32(&mut list)?;
        let _version_and_flags = (take_u32(&mut list)?, take_u32(&mut list)?);
        let size = take_u32(&mut list)? as usize;
        let (mut params, rest) = list.split_at_checked(size)?;
        list = rest;
        match id {
            WARP_RECTILINEAR => {
                let planes = take_u32(&mut params)?;
                let k: Vec<[f32; 4]> = (0..planes.min(3))
                    .map(|_| {
                        let v = take_f64s::<6>(&mut params)?;
                        Some([v[0], v[1], v[2], v[3]])
                    })
                    .collect::<Option<_>>()?;
                // Source radius over the corrected one.
                let bend = |k: [f32; 4], r: f32| {
                    let r2 = r * r;
                    k[0] + r2 * (k[1] + r2 * (k[2] + r2 * k[3]))
                };
                let green = *k.get(1).or(k.first())?;
                out.distortion = sample(&|r| bend(green, r));
                out.camera.distortion = true;
                if let [red, _, blue] = k[..] {
                    out.ca_red = sample(&|r| bend(red, r) / bend(green, r));
                    out.ca_blue = sample(&|r| bend(blue, r) / bend(green, r));
                    out.camera.ca = true;
                }
            }
            FIX_VIGNETTE_RADIAL => {
                let k = take_f64s::<5>(&mut params)?;
                out.vignetting = sample(&|r| {
                    let r2 = r * r;
                    let more = k.iter().rev().fold(0.0, |sum, k| (sum + k) * r2);
                    1.0 / (1.0 + more).max(0.1)
                });
                out.camera.vignetting = true;
            }
            _ => {}
        }
    }
    let sane = |k: &Vec<f32>| k.iter().all(|v| (0.3..3.0).contains(v));
    let all = [&out.distortion, &out.vignetting, &out.ca_red, &out.ca_blue];
    (out.camera.any() && all.into_iter().all(sane)).then_some(out)
}

/// Opcode lists are big-endian whatever the file is.
fn take_u32(b: &mut &[u8]) -> Option<u32> {
    let (v, rest) = b.split_first_chunk()?;
    *b = rest;
    Some(u32::from_be_bytes(*v))
}

fn take_f64s<const N: usize>(b: &mut &[u8]) -> Option<[f32; N]> {
    let mut out = [0.0; N];
    for v in &mut out {
        let (bytes, rest) = b.split_first_chunk()?;
        *v = f64::from_be_bytes(*bytes) as f32;
        *b = rest;
    }
    Some(out)
}
