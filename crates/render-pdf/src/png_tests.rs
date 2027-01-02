use super::*;

/// Build a minimal valid PNG file with the given pixel data.
///
/// `color_type`: 0=gray, 2=RGB, 4=gray+alpha, 6=RGBA
/// `pixels`: raw pixel data (row-major, no filter bytes — filter 0 is added).
fn build_png(width: u32, height: u32, bit_depth: u8, color_type: u8, pixels: &[u8]) -> Vec<u8> {
    let channels: usize = match color_type {
        0 => 1,
        2 => 3,
        4 => 2,
        6 => 4,
        _ => panic!("unsupported color type"),
    };
    let bytes_per_sample = if bit_depth == 16 { 2 } else { 1 };
    let row_bytes = width as usize * channels * bytes_per_sample;

    // Build raw data with filter byte 0 (None) per row.
    let mut raw = Vec::new();
    for row in 0..height as usize {
        raw.push(0); // filter None
        let start = row * row_bytes;
        raw.extend_from_slice(&pixels[start..start + row_bytes]);
    }

    // Compress with zlib.
    let idat_payload = zlib_compress(&raw).expect("compression should succeed");

    let mut png = Vec::new();
    png.extend_from_slice(&PNG_SIGNATURE);

    // IHDR
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.push(bit_depth);
    ihdr.push(color_type);
    ihdr.push(0); // compression
    ihdr.push(0); // filter
    ihdr.push(0); // interlace
    write_png_chunk(&mut png, b"IHDR", &ihdr);

    // IDAT
    write_png_chunk(&mut png, b"IDAT", &idat_payload);

    // IEND
    write_png_chunk(&mut png, b"IEND", &[]);

    png
}

/// Build a minimal indexed PNG (color type 3) with a PLTE chunk.
fn build_indexed_png(width: u32, height: u32, palette: &[u8], indices: &[u8]) -> Vec<u8> {
    let row_bytes = width as usize;

    let mut raw = Vec::new();
    for row in 0..height as usize {
        raw.push(0); // filter None
        let start = row * row_bytes;
        raw.extend_from_slice(&indices[start..start + row_bytes]);
    }

    let idat_payload = zlib_compress(&raw).expect("compression should succeed");

    let mut png = Vec::new();
    png.extend_from_slice(&PNG_SIGNATURE);

    // IHDR
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.push(8); // bit depth
    ihdr.push(3); // color type indexed
    ihdr.push(0);
    ihdr.push(0);
    ihdr.push(0);
    write_png_chunk(&mut png, b"IHDR", &ihdr);

    // PLTE
    write_png_chunk(&mut png, b"PLTE", palette);

    // IDAT
    write_png_chunk(&mut png, b"IDAT", &idat_payload);

    // IEND
    write_png_chunk(&mut png, b"IEND", &[]);

    png
}

fn write_png_chunk(out: &mut Vec<u8>, chunk_type: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(chunk_type);
    out.extend_from_slice(data);
    // CRC32 over type + data
    let mut crc_data = Vec::new();
    crc_data.extend_from_slice(chunk_type);
    crc_data.extend_from_slice(data);
    let crc = crc32(&crc_data);
    out.extend_from_slice(&crc.to_be_bytes());
}

/// Simple CRC-32 (PNG uses CRC-32/ISO-3309).
fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            if crc & 1 != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

#[test]
fn test_parse_png_rgb() {
    // 2x2 RGB image (color type 2)
    let pixels = vec![
        255, 0, 0, 0, 255, 0, // row 0: red, green
        0, 0, 255, 255, 255, 255, // row 1: blue, white
    ];
    let png = build_png(2, 2, 8, 2, &pixels);
    let info = parse_png(&png).expect("should parse");
    assert_eq!(info.width, 2);
    assert_eq!(info.height, 2);
    assert_eq!(info.bit_depth, 8);
    assert_eq!(info.colors, 3);
    assert!(info.palette.is_none());
    assert!(info.smask.is_none());
}

#[test]
fn test_parse_png_grayscale() {
    // 3x1 grayscale image (color type 0)
    let pixels = vec![0, 128, 255];
    let png = build_png(3, 1, 8, 0, &pixels);
    let info = parse_png(&png).expect("should parse");
    assert_eq!(info.width, 3);
    assert_eq!(info.height, 1);
    assert_eq!(info.colors, 1);
    assert!(info.smask.is_none());
}

#[test]
fn test_parse_png_rgba_separates_alpha() {
    // 2x1 RGBA image (color type 6)
    let pixels = vec![
        255, 0, 0, 128, // red, alpha 128
        0, 255, 0, 255, // green, alpha 255
    ];
    let png = build_png(2, 1, 8, 6, &pixels);
    let info = parse_png(&png).expect("should parse RGBA");
    assert_eq!(info.width, 2);
    assert_eq!(info.height, 1);
    assert_eq!(info.colors, 3); // RGB after alpha removal
    assert!(info.smask.is_some());

    // Verify the color data by decompressing the IDAT.
    let mut decoder = ZlibDecoder::new(info.idat_data.as_slice());
    let mut color = Vec::new();
    decoder.read_to_end(&mut color).unwrap();
    // Row: filter(0) + R G B R G B
    assert_eq!(color, vec![0, 255, 0, 0, 0, 255, 0]);

    // Verify alpha data.
    let mut decoder = ZlibDecoder::new(info.smask.as_ref().unwrap().as_slice());
    let mut alpha = Vec::new();
    decoder.read_to_end(&mut alpha).unwrap();
    // Row: filter(0) + alpha alpha
    assert_eq!(alpha, vec![0, 128, 255]);
}

#[test]
fn test_parse_png_gray_alpha() {
    // 2x1 gray+alpha image (color type 4)
    let pixels = vec![
        100, 200, // gray 100, alpha 200
        50, 100, // gray 50, alpha 100
    ];
    let png = build_png(2, 1, 8, 4, &pixels);
    let info = parse_png(&png).expect("should parse gray+alpha");
    assert_eq!(info.colors, 1); // grayscale after alpha removal
    assert!(info.smask.is_some());

    let mut decoder = ZlibDecoder::new(info.idat_data.as_slice());
    let mut color = Vec::new();
    decoder.read_to_end(&mut color).unwrap();
    assert_eq!(color, vec![0, 100, 50]);

    let mut decoder = ZlibDecoder::new(info.smask.as_ref().unwrap().as_slice());
    let mut alpha = Vec::new();
    decoder.read_to_end(&mut alpha).unwrap();
    assert_eq!(alpha, vec![0, 200, 100]);
}

#[test]
fn test_parse_png_indexed() {
    // 2x1 indexed image with 2-color palette
    let palette = vec![255, 0, 0, 0, 0, 255]; // red, blue
    let indices = vec![0, 1]; // pixel 0 = red, pixel 1 = blue
    let png = build_indexed_png(2, 1, &palette, &indices);
    let info = parse_png(&png).expect("should parse indexed");
    assert_eq!(info.colors, 3); // presented as RGB via palette
    assert!(info.palette.is_some());
    assert_eq!(info.palette.as_ref().unwrap(), &palette);
}

#[test]
fn test_parse_png_invalid_signature() {
    assert!(parse_png(b"not a png").is_none());
    assert!(parse_png(&[]).is_none());
}

#[test]
fn when_a_png_is_interlaced_it_is_not_embedded() {
    let pixels = vec![0, 128, 255];
    let mut png = build_png(3, 1, 8, 0, &pixels);
    assert!(parse_png(&png).is_some());
    png[28] = 1;
    assert!(parse_png(&png).is_none());
}

#[test]
fn when_a_png_chunk_length_runs_past_the_end_the_chunk_is_ignored() {
    let mut png = build_png(3, 1, 8, 0, &[0, 128, 255]);
    let iend = png.len() - 12;
    png[iend..iend + 4].copy_from_slice(&u32::MAX.to_be_bytes());
    assert!(parse_png(&png).is_some());
}

#[test]
fn test_parse_png_no_idat() {
    let mut png = Vec::new();
    png.extend_from_slice(&PNG_SIGNATURE);
    // IHDR only, no IDAT
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&2u32.to_be_bytes());
    ihdr.extend_from_slice(&2u32.to_be_bytes());
    ihdr.push(8);
    ihdr.push(2); // RGB
    ihdr.extend_from_slice(&[0, 0, 0]);
    write_png_chunk(&mut png, b"IHDR", &ihdr);
    write_png_chunk(&mut png, b"IEND", &[]);
    assert!(parse_png(&png).is_none());
}

#[test]
fn test_embedded_image_num_objects_jpeg() {
    let img = EmbeddedImage {
        width: 10,
        height: 10,
        format: ImageFormat::Jpeg {
            data: vec![],
            components: 3,
        },
    };
    assert_eq!(img.num_pdf_objects(), 1);
}

#[test]
fn test_embedded_image_num_objects_png_no_alpha() {
    let img = EmbeddedImage {
        width: 10,
        height: 10,
        format: ImageFormat::Png {
            idat_data: vec![],
            bit_depth: 8,
            colors: 3,
            palette: None,
            smask: None,
            smask_bit_depth: 8,
            color_key: None,
        },
    };
    assert_eq!(img.num_pdf_objects(), 1);
}

#[test]
fn test_embedded_image_num_objects_png_with_alpha() {
    let img = EmbeddedImage {
        width: 10,
        height: 10,
        format: ImageFormat::Png {
            idat_data: vec![],
            bit_depth: 8,
            colors: 3,
            palette: None,
            smask: Some(vec![1, 2, 3]),
            smask_bit_depth: 8,
            color_key: None,
        },
    };
    assert_eq!(img.num_pdf_objects(), 2);
}

#[test]
fn test_paeth_predictor() {
    // Standard cases from the PNG specification.
    // Paeth(a, b, c): p = a + b - c
    assert_eq!(paeth_predictor(0, 0, 0), 0);
    // a=10, b=20, c=15: p=15, pa=5, pb=5, pc=0 → c (pc smallest)
    assert_eq!(paeth_predictor(10, 20, 15), 15);
    // a=10, b=10, c=10: p=10, pa=0, pb=0, pc=0 → a (pa<=pb and pa<=pc)
    assert_eq!(paeth_predictor(10, 10, 10), 10);
}

#[test]
fn test_render_songs_with_warnings_empty_slice() {
    let songs: Vec<chordsketch_chordpro::ast::Song> = Vec::new();
    let result = render_songs(&songs, &RenderOptions::new());
    // Should not panic and should return empty output.
    assert!(result.output.is_empty());
}
