#![cfg(test)]

#[path = "common/ids.rs"]
mod ids;

use editor_core::{CelPosition, EditorError, PngPalette, Project};
use ids::known_project;
use png::{BitDepth::*, ColorType::*};

#[test]
fn req_024_rgba_import_preserves_visible_colors_in_first_use_order() {
    let [none, clear, half, full] = [[0; 4], [1, 2, 3, 0], [1, 2, 3, 128], [3, 4, 5, 255]];
    let png = image((3, 2), Rgba, Eight, &[], &[], [full, half, clear, none, full, half].as_flattened());
    let (project, change) = Project::from_png("sprite", &png).unwrap();
    assert_eq!(change, PngPalette::Created);
    assert_eq!(project.images()[0].colors(), &[[0; 4], [3, 4, 5, 255], [1, 2, 3, 128]]);
    assert_eq!(project.images()[0].pixels(CelPosition::FIRST).unwrap(), [1, 2, 0, 0, 1, 2]);
    assert_eq!(known_project(&Project::from_png("sprite", &project.images()[0].to_png(0).unwrap()).unwrap().0), known_project(&project));
}

fn image(size: (u32, u32), kind: png::ColorType, depth: png::BitDepth, palette: &[u8], alpha: &[u8], data: &[u8]) -> Vec<u8> {
    let mut bytes = vec![];
    let mut encoder = png::Encoder::new(&mut bytes, size.0, size.1);
    encoder.set_color(kind);
    encoder.set_depth(depth);
    if !palette.is_empty() {
        encoder.set_palette(palette);
    }
    if !alpha.is_empty() {
        encoder.set_trns(alpha);
    }
    let mut writer = encoder.write_header().expect("valid test header");
    writer.write_image_data(data).expect("complete test pixels");
    writer.finish().expect("complete test PNG");
    bytes
}

#[test]
fn req_024_only_the_first_transparent_index_moves_and_padding_never_becomes_a_pixel() {
    for (alpha, change, expected) in [
        (&[0, 0, 128][..], PngPalette::Kept, [0, 1, 2, 2, 1, 0]),
        (&[128, 0, 0], PngPalette::Moved(1), [1, 0, 2, 2, 0, 1]),
        (&[], PngPalette::Shifted, [1, 2, 3, 3, 2, 1]),
    ] {
        let png = image((3, 2), Indexed, Two, &[1, 2, 3, 4, 5, 6, 4, 5, 6], alpha, &[0x1b, 0x93]);
        let (p, c) = Project::from_png("sprite", &png).unwrap();
        assert_eq!(c, change);
        assert_eq!(p.images()[0].pixels(CelPosition::FIRST).unwrap(), expected);
        for (i, [r, g, b]) in [[1, 2, 3], [4, 5, 6], [4, 5, 6]].into_iter().enumerate() {
            assert_eq!(p.images()[0].colors()[expected[i] as usize], [r, g, b, alpha.get(i).copied().unwrap_or(255)]);
        }
    }
}

#[test]
fn req_024_only_the_last_unused_color_can_make_room_for_transparency() {
    let palette: Vec<_> = (0..=255).flat_map(|i| [i, 1, 2]).collect();
    for n in [255, 256] {
        let png = image((2, 1), Indexed, Eight, &palette[..3 * n], &[], &[0, (n - 1) as u8]);
        let (p, c) = Project::from_png("sprite", &png).unwrap();
        assert_eq!(c, if n == 255 { PngPalette::Shifted } else { PngPalette::Removed(254, [254, 1, 2, 255]) });
        assert_eq!(p.images()[0].colors().len(), 256);
        assert_eq!(p.images()[0].pixels(CelPosition::FIRST).unwrap(), [1, 255]);
    }
    let png = image((256, 1), Indexed, Eight, &palette, &[], &(0..=255).collect::<Vec<_>>());
    assert_eq!(Project::from_png("sprite", &png), Err(EditorError::PaletteFull));
    let png = image((1, 1), Indexed, One, &palette[..3], &[], &[128]);
    assert_eq!(Project::from_png("sprite", &png), Err(EditorError::IndexOutsidePalette));
}

#[test]
fn req_027_png_size_and_dimensions_are_checked_before_image_data() {
    let limit = 16 * 1024 * 1024;
    for len in [limit - 1, limit] {
        Project::check_png_size_bytes(len).unwrap();
    }
    assert_eq!(Project::from_png("sprite", &vec![0; limit + 1]), Err(EditorError::PngTooLarge));
    for size in [(1025, 1), (1, 1025)] {
        let bytes = image(size, Grayscale, Eight, &[], &[], &[0; 1025]);
        assert_eq!(Project::from_png("sprite", &bytes[..33]), Err(EditorError::PngDimensions));
    }
    let bytes = image((1024, 1024), Rgba, Sixteen, &[], &[], &vec![0; 8 * 1024 * 1024]);
    assert_eq!(Project::from_png("sprite", &bytes).unwrap().0.images()[0].colors(), &[[0; 4]]);
    assert_eq!(Project::from_png(&"x".repeat(301), &bytes), Err(EditorError::NameTooLong), "a long file name is refused, not cut");
    let blank = Project::from_png("\u{3000}", &bytes).unwrap_err();
    assert_eq!((blank, blank.to_string().as_str()), (EditorError::InvalidLayerName, "a name needs non-whitespace text"), "it names the image too");
}

#[test]
fn req_027_animation_is_refused() {
    let mut bytes = vec![];
    let mut e = png::Encoder::new(&mut bytes, 1, 1);
    e.set_animated(1, 0).unwrap();
    let mut w = e.write_header().unwrap();
    w.write_image_data(&[0]).unwrap();
    w.finish().unwrap();
    assert_eq!(Project::from_png("sprite", &bytes), Err(EditorError::AnimatedPng));
}

#[test]
fn req_024_transparency_is_compared_before_scaling_or_truncation() {
    for (kind, depth, data, alpha, expected) in [
        (Grayscale, One, &[128][..], &[0, 0][..], [255; 4]),
        (Grayscale, Two, &[96], &[0, 2], [85, 85, 85, 255]),
        (Grayscale, Four, &[0x37], &[0, 7], [51, 51, 51, 255]),
        (Grayscale, Eight, &[12, 13], &[0, 13], [12, 12, 12, 255]),
        (Grayscale, Sixteen, &[12, 1, 12, 2], &[12, 2], [12, 12, 12, 255]),
        (Rgb, Sixteen, &[1, 2, 3, 4, 5, 6, 1, 2, 3, 4, 5, 7], &[1, 2, 3, 4, 5, 7], [1, 3, 5, 255]),
        (Rgb, Eight, &[1, 2, 3, 4, 5, 6], &[0, 4, 0, 5, 0, 6], [1, 2, 3, 255]),
        (GrayscaleAlpha, Eight, &[1, 128, 1, 0], &[], [1, 1, 1, 128]),
        (GrayscaleAlpha, Sixteen, &[1, 2, 128, 3, 1, 2, 0, 1], &[], [1, 1, 1, 128]),
        (Rgba, Sixteen, &[1, 2, 3, 4, 5, 6, 7, 8, 1, 2, 3, 4, 5, 6, 0, 1], &[], [1, 3, 5, 7]),
    ] {
        let (p, _) = Project::from_png("sprite", &image((2, 1), kind, depth, &[], alpha, data)).unwrap();
        assert_eq!(p.images()[0].colors(), &[[0; 4], expected], "{kind:?} {depth:?}");
        assert_eq!(p.images()[0].pixels(CelPosition::FIRST).unwrap(), [1, 0]);
    }
}

#[test]
fn req_024_transparency_counts_towards_the_color_limit() {
    for n in [254, 255, 256, 257] {
        let data: Vec<_> = (0..n).flat_map(|i: u32| [i as u8, (i >> 8) as u8, 0]).collect();
        let result = Project::from_png("sprite", &image((n, 1), Rgb, Eight, &[], &[], &data));
        if n <= 255 {
            assert_eq!(result.unwrap().0.images()[0].colors().len(), n as usize + 1);
        } else {
            assert_eq!(result, Err(EditorError::TooManyColors));
        }
    }
}
const ADAM7: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 3, 0, 0, 0, 2, 1, 3, 0, 0, 1, 208, 189, 196, 207, 0, 0, 0, 6, 80, 76, 84, 69, 0, 1,
    2, 3, 4, 5, 36, 78, 215, 38, 0, 0, 0, 16, 73, 68, 65, 84, 120, 156, 99, 104, 96, 104, 96, 96, 96, 112, 0, 0, 6, 72, 1, 65, 125, 120, 78, 55, 0, 0, 0, 0,
    73, 69, 78, 68, 174, 66, 96, 130,
];

#[test]
fn req_024_adam7_reassembles_packed_rows() {
    assert_eq!(Project::from_png("sprite", ADAM7).unwrap().0.images()[0].pixels(CelPosition::FIRST).unwrap(), [2, 1, 2, 1, 2, 1]);
    let png = image((1, 1), Indexed, Four, &[1, 2, 3], &[], &[15]);
    assert_eq!(Project::from_png("sprite", &png).unwrap().0.images()[0].pixels(CelPosition::FIRST).unwrap(), [1]);
}

#[test]
fn req_027_palette_chunks_with_too_many_entries_are_refused() {
    for (depth, palette, alpha) in [(One, &[1; 9][..], &[][..]), (Eight, &[1; 3], &[255, 0])] {
        let png = image((1, 1), Indexed, depth, palette, alpha, &[0]);
        assert_eq!(Project::from_png("sprite", &png), Err(EditorError::InvalidPng), "{depth:?}");
    }
}

#[test]
fn req_027_truncation_and_corruption_do_not_panic() {
    for input in [ADAM7, &image((1, 1), Indexed, Eight, &[1, 2, 3], &[0], &[0])] {
        for i in 0..input.len() {
            assert!(Project::from_png("sprite", &input[..i]).is_err(), "cut at {i}");
            let mut changed = input.to_vec();
            changed[i] ^= 1;
            assert!(Project::from_png("sprite", &changed).is_err(), "one bit changed at {i}");
        }
    }
    let mut missing = ADAM7.to_vec();
    missing.drain(33..51);
    assert!(Project::from_png("sprite", &missing).is_err());
    let mut extra = ADAM7.to_vec();
    extra.splice(79..79, ADAM7[51..79].iter().copied());
    assert_eq!(
        Project::from_png("sprite", &extra).unwrap().0.images()[0].pixels(CelPosition::FIRST).unwrap(),
        [2, 1, 2, 1, 2, 1],
        "a second copy of the pixels is ignored"
    );
}
