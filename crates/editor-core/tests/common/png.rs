pub fn decode(png: &[u8]) -> (u32, u32, Vec<[u8; 4]>) {
    let mut reader = png::Decoder::new(std::io::Cursor::new(png)).read_info().expect("a readable PNG");
    let mut rgba = vec![0; reader.output_buffer_size().expect("a bounded image")];
    let frame = reader.next_frame(&mut rgba).expect("one frame");
    assert_eq!((frame.color_type, frame.bit_depth), (png::ColorType::Rgba, png::BitDepth::Eight), "RGBA samples of eight bits");
    (frame.width, frame.height, rgba.as_chunks().0.to_vec())
}
