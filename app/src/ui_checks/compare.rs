//! Decoded PNG comparison for the offline review report. Use the same PNG
//! reader as the desktop on both hosts. Changed regions include every pixel.
use image::{Rgba, RgbaImage};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    io::{self, BufRead},
    path::{Path, PathBuf},
};

#[derive(Deserialize)]
struct Pair {
    before: Option<PathBuf>,
    after: PathBuf,
    diff: PathBuf,
    size: (u32, u32),
}

fn read(path: &Path, size: (u32, u32)) -> Result<RgbaImage, String> {
    let reader = image::ImageReader::open(path).map_err(|e| e.to_string())?;
    let actual = reader.into_dimensions().map_err(|e| e.to_string())?;
    if actual != size {
        return Err(format!("expected {size:?}, got {actual:?}"));
    }
    let img = image::open(path).map_err(|e| e.to_string())?.into_rgba8();
    // Screenshots are opaque. RGB noise under a transparent alpha channel
    // can otherwise make an empty capture appear to contain real content.
    if img.pixels().any(|p| p[3] != 255) {
        return Err("unexpected transparency in desktop frame".into());
    }
    if img.pixels().all(|p| p == img.get_pixel(0, 0)) {
        return Err("empty frame".into());
    }
    Ok(img)
}

fn compare_pair(pair: Pair) -> Result<Value, String> {
    let mut image = read(&pair.after, pair.size)?;
    let Some(path) = &pair.before else {
        return Ok(json!({"new":true}));
    };
    let old = read(path, pair.size)?;
    if old == image {
        return Ok(json!({"pixels":0}));
    }
    let (w, h) = pair.size;
    let (mut left, mut top, mut right, mut bottom) = (w, h, 0, 0);
    let mut count = 0;
    for (x, y, p) in image.enumerate_pixels_mut() {
        let [r, g, b, a] = p.0;
        if p != old.get_pixel(x, y) {
            count += 1;
            left = left.min(x);
            top = top.min(y);
            right = right.max(x + 1);
            bottom = bottom.max(y + 1);
            *p = Rgba([246, 55, 96, 255]);
        } else {
            let grey = (u16::from(r) + u16::from(g) * 2 + u16::from(b)) / 8;
            let muted = grey as u8 + 90;
            *p = Rgba([muted, muted, muted, a]);
        }
    }
    image.save(&pair.diff).map_err(|e| e.to_string())?;
    Ok(json!({"pixels":count,"bounds":[left,top,right,bottom]}))
}

/// The driver sends one pair per line and checks for missing or failed replies.
pub(crate) fn compare() -> eframe::Result {
    for input in io::stdin().lock().lines() {
        let pair: Pair = serde_json::from_str(&input.unwrap()).expect("invalid pair of frames");
        let result = compare_pair(pair).unwrap_or_else(|error| json!({"error":error}));
        println!("{result}");
    }
    Ok(())
}
