use std::{borrow::Cow, collections::HashSet, fmt, io, iter, marker::PhantomData};

use serde::{
    Deserialize, Deserializer, Serialize,
    de::{IgnoredAny, MapAccess, SeqAccess, Visitor, value::MapAccessDeserializer},
};
use serde_json::ser::{CompactFormatter, Formatter, Serializer};
use uuid::Uuid;

use super::{Cel, EditorError, Image, LIMITS, Layer, Project, ProjectId};

pub(super) const SCHEMA_VERSION: i128 = 4;

#[derive(Deserialize)]
struct Version {
    schema_version: i128,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document<'a> {
    schema_version: i128,
    id: ProjectId,
    name: Cow<'a, str>,
    #[serde(deserialize_with = "images")]
    images: Cow<'a, [Image]>,
}

impl Project {
    pub fn check_json_size_bytes(bytes: usize) -> Result<(), EditorError> {
        if bytes > LIMITS.json_bytes {
            return Err(EditorError::ResourceLimit);
        }
        Ok(())
    }

    pub fn from_json(bytes: impl AsRef<[u8]>) -> Result<Self, EditorError> {
        Self::check_json_size_bytes(bytes.as_ref().len())?;
        let json = str::from_utf8(bytes.as_ref()).map_err(|_| EditorError::InvalidJson)?;
        let Object(version) = serde_json::from_str::<Object<Version>>(json).map_err(|_| EditorError::InvalidJson)?;
        if version.schema_version != SCHEMA_VERSION {
            return Err(EditorError::UnsupportedFormat);
        }
        let Object(document) = serde_json::from_str::<Object<Document>>(json).map_err(|_| EditorError::InvalidJson)?;
        super::check_name_size(&document.name)?;
        let mut images = document.images.into_owned();
        if images.len() > LIMITS.images {
            return Err(EditorError::ResourceLimit);
        }
        for image in &images {
            image.check_counts()?;
        }
        if images.is_empty()
            || has_repeats(images.iter().map(|image| image.id.0))
            || has_repeats(images.iter().flat_map(|image| &image.layers).map(|layer| layer.id.0))
            || has_repeats(images.iter().flat_map(|image| &image.frames).map(|frame| frame.id.0))
        {
            return Err(EditorError::InvalidJson);
        }
        for image in &mut images {
            image.check_contents_and_order_cels()?;
        }
        let mut project = Self { id: document.id, name: document.name.into_owned(), images };
        project.check_json_size()?;
        Ok(project)
    }

    pub fn to_json(&self) -> Result<String, EditorError> {
        let mut output = Vec::new();
        self.write_json(&mut output, LIMITS.json_bytes)?;
        let Ok(json) = String::from_utf8(output) else { unreachable!("serde_json writes valid UTF-8") };
        Ok(json)
    }

    pub(crate) fn check_json_size(&mut self) -> Result<(), EditorError> {
        let mut room = LIMITS.json_bytes;
        for image in &self.images {
            let blank: Vec<_> = image.layers.iter().map(|layer| Cel { layer_id: layer.id, pixels: Vec::new() }).collect();
            let headers = serde_json::to_string(&blank).map_err(|_| EditorError::ResourceLimit)?.len() - "[]".len();
            let frame_cels = headers + 2 * blank.len() * image.pixel_count();
            let colors = image.palette.len() * r##""#RRGGBBAA","##.len() - ",".len();
            room = room.checked_sub(colors + image.frames.len() * frame_cels).ok_or(EditorError::ResourceLimit)?;
        }
        let detached: Vec<_> = self.images.iter_mut().map(Image::take_colors_and_cels).collect();
        let result = self.write_json(io::sink(), room);
        for (image, (palette, cels)) in self.images.iter_mut().zip(detached) {
            image.palette = palette;
            for (frame, cels) in image.frames.iter_mut().zip(cels) {
                frame.cels = cels;
            }
        }
        result
    }

    fn write_json(&self, output: impl io::Write, remaining: usize) -> Result<(), EditorError> {
        let document = Document { schema_version: SCHEMA_VERSION, id: self.id, name: Cow::Borrowed(&self.name), images: Cow::Borrowed(&self.images) };
        let lines = FrameLines { is_key: false, is_frames: false, arrays: Vec::new() };
        document.serialize(&mut Serializer::with_formatter(JsonWriter { output, remaining }, lines)).map_err(|_| EditorError::ResourceLimit)
    }
}

impl Image {
    fn take_colors_and_cels(&mut self) -> (Vec<[u8; 4]>, Vec<Vec<Cel>>) {
        (std::mem::take(&mut self.palette), self.frames.iter_mut().map(|frame| std::mem::take(&mut frame.cels)).collect())
    }

    fn check_counts(&self) -> Result<(), EditorError> {
        if self.layers.len() > LIMITS.layers || self.frames.len() > LIMITS.frames || self.frames.iter().any(|frame| frame.cels.len() > LIMITS.layers) {
            return Err(EditorError::ResourceLimit);
        }
        if self.layers.is_empty() || self.frames.is_empty() || self.frames.iter().any(|frame| frame.cels.len() != self.layers.len()) {
            return Err(EditorError::InvalidJson);
        }
        Ok(())
    }

    fn check_contents_and_order_cels(&mut self) -> Result<(), EditorError> {
        super::validate_palette(&self.palette)?;
        if self.frames.iter().any(|frame| !LIMITS.duration_ms.contains(&frame.duration_ms)) {
            return Err(EditorError::InvalidInput);
        }
        let names = iter::once(&self.name).chain(self.layers.iter().map(|layer| &layer.name)).map(|name| Layer::validate_name(name));
        let ranges = self.ranges.iter().enumerate().map(|(index, range)| self.check_range_at(index, range));
        for checked in names.chain(ranges) {
            checked.map_err(|error| match error {
                EditorError::InvalidLayerName | EditorError::InvalidInput => EditorError::InvalidJson,
                _ => error,
            })?;
        }
        for (i, layer) in self.layers.iter().enumerate() {
            for frame in &mut self.frames {
                let offset = frame.cels[i..].iter().position(|cel| cel.layer_id == layer.id).ok_or(EditorError::InvalidReference)?;
                frame.cels.swap(i, i + offset);
                let pixels = &frame.cels[i].pixels;
                super::validate_pixels(self.width, self.height, pixels)?;
                for &index in pixels {
                    super::palette_entry(&self.palette, index)?;
                }
            }
        }
        Ok(())
    }
}

struct FrameLines {
    is_key: bool,
    is_frames: bool,
    arrays: Vec<bool>,
}

impl Formatter for FrameLines {
    fn begin_object_key<W: io::Write + ?Sized>(&mut self, writer: &mut W, first: bool) -> io::Result<()> {
        self.is_key = true;
        CompactFormatter.begin_object_key(writer, first)
    }

    fn end_object_key<W: io::Write + ?Sized>(&mut self, _: &mut W) -> io::Result<()> {
        self.is_key = false;
        Ok(())
    }

    fn write_string_fragment<W: io::Write + ?Sized>(&mut self, writer: &mut W, fragment: &str) -> io::Result<()> {
        if self.is_key {
            self.is_frames = fragment == "frames";
        }
        CompactFormatter.write_string_fragment(writer, fragment)
    }

    fn begin_array<W: io::Write + ?Sized>(&mut self, writer: &mut W) -> io::Result<()> {
        self.arrays.push(self.is_frames);
        CompactFormatter.begin_array(writer)
    }

    fn begin_array_value<W: io::Write + ?Sized>(&mut self, writer: &mut W, first: bool) -> io::Result<()> {
        CompactFormatter.begin_array_value(writer, first)?;
        if self.arrays.last() == Some(&true) {
            writer.write_all(b"\n")?;
        }
        Ok(())
    }

    fn end_array<W: io::Write + ?Sized>(&mut self, writer: &mut W) -> io::Result<()> {
        if self.arrays.pop() == Some(true) {
            writer.write_all(b"\n")?;
        }
        CompactFormatter.end_array(writer)
    }
}

fn images<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Cow<'static, [Image]>, D::Error> {
    entries::<{ LIMITS.images }, _, _>(deserializer).map(Cow::Owned)
}

fn has_repeats(mut ids: impl Iterator<Item = Uuid>) -> bool {
    let mut seen = HashSet::new();
    !ids.all(|id| seen.insert(id))
}

struct JsonWriter<W> {
    output: W,
    remaining: usize,
}

impl<W: io::Write> io::Write for JsonWriter<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > self.remaining {
            return Err(io::ErrorKind::WriteZero.into());
        }
        let written = self.output.write(bytes)?;
        self.remaining -= written;
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.output.flush()
    }
}

pub(crate) struct Object<T>(pub(crate) T);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Object<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(Object(PhantomData))
    }
}

impl<'de, T: Deserialize<'de>> Visitor<'de> for Object<PhantomData<T>> {
    type Value = Object<T>;

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("a JSON object")
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
        T::deserialize(MapAccessDeserializer::new(map)).map(Object)
    }
}

pub(super) fn entries<'de, const LIMIT: usize, D: Deserializer<'de>, T: Deserialize<'de>>(deserializer: D) -> Result<Vec<T>, D::Error> {
    deserializer.deserialize_seq(Entries::<Object<T>>(LIMIT, PhantomData)).map(|entries| entries.into_iter().map(|Object(value)| value).collect())
}

pub(crate) struct Entries<T>(pub(crate) usize, pub(crate) PhantomData<T>);

impl<'de, T: Deserialize<'de>> Visitor<'de> for Entries<T> {
    type Value = Vec<T>;

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(formatter, "at most {} entries", self.0)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        let mut values = Vec::new();
        while values.len() <= self.0 {
            let Some(value) = seq.next_element()? else { return Ok(values) };
            values.push(value);
        }
        while seq.next_element::<IgnoredAny>()?.is_some() {}
        Ok(values)
    }
}

pub(crate) mod pixels {
    use super::LIMITS;
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    pub fn serialize<S: Serializer>(pixels: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&hex(pixels))
    }

    pub(crate) fn hex(pixels: &[u8]) -> String {
        const HEX: &[u8; 16] = b"0123456789ABCDEF";
        let mut text = String::with_capacity(pixels.len() * 2);
        for &pixel in pixels {
            text.push(char::from(HEX[usize::from(pixel >> 4)]));
            text.push(char::from(HEX[usize::from(pixel & 15)]));
        }
        text
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
        let text = String::deserialize(deserializer)?;
        if !text.len().is_multiple_of(2) || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(D::Error::custom("expected two hex digits per pixel"));
        }
        Ok(text.as_bytes().chunks(2).take(LIMITS.pixels + 1).filter_map(index).collect())
    }

    pub(crate) fn index(pair: &[u8]) -> Option<u8> {
        let &[high, low] = pair else { return None };
        let digit = |byte| char::from(byte).to_digit(16);
        Some((digit(high)? * 16 + digit(low)?) as u8)
    }
}

pub(crate) mod colors {
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    use super::{Entries, LIMITS, PhantomData};

    pub fn serialize<S: Serializer>(colors: &[[u8; 4]], serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(colors.iter().map(|&rgba| format!("#{:08X}", u32::from_be_bytes(rgba))))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<[u8; 4]>, D::Error> {
        deserializer.deserialize_seq(Entries::<String>(LIMITS.palette_entries, PhantomData))?.iter().map(|color| parse(color)).collect()
    }

    pub(crate) fn deserialize_one<'de, D: Deserializer<'de>>(deserializer: D) -> Result<[u8; 4], D::Error> {
        parse(&String::deserialize(deserializer)?)
    }

    fn parse<E: Error>(color: &str) -> Result<[u8; 4], E> {
        let hex = color
            .strip_prefix('#')
            .filter(|hex| hex.len() == 8 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or_else(|| E::custom("expected #RRGGBBAA"))?;
        u32::from_str_radix(hex, 16).map(u32::to_be_bytes).map_err(E::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Cel, EditorError, Frame, FrameId, FrameRange, ImageId, LIMITS, LayerId, Project};

    #[test]
    fn req_027_decoding_keeps_one_extra_entry_to_detect_oversized_palettes_and_pixels() {
        let colors = r##""#00000000","##.repeat(LIMITS.palette_entries + 1);
        let palette = format!(r##"[{colors}"#00000000"]"##);
        let decoded = super::colors::deserialize(&mut serde_json::Deserializer::from_str(&palette)).expect("decode palette");
        assert_eq!(decoded.len(), LIMITS.palette_entries + 1, "only the first excess color is retained");

        let pixels = "00".repeat(LIMITS.pixels + 2);
        let cel = format!(r#"{{"layer_id":"ab7f0e7a-8cab-4bc0-8e64-9aa9cfd81fd1","pixels":"{pixels}"}}"#);
        assert_eq!(serde_json::from_str::<Cel>(&cel).expect("decode cel").pixels.len(), LIMITS.pixels + 1, "only the first excess pixel is retained");
    }

    #[test]
    fn req_006_the_size_check_agrees_with_the_written_bytes_around_the_limit() {
        let names = ["Star", "\"\\\u{1}\n\0\u{7f}", "星と\u{2028}", "🌟é"];
        let most_layers = LIMITS.layers;
        for (images, layers, frames) in
            [(1, 1, 1), (1, 1, LIMITS.frames), (1, most_layers, 1), (1, most_layers, 6), (1, most_layers, LIMITS.frames), (2, 3, 5), (LIMITS.images, 2, 3)]
        {
            let mut project = Project::new(&names.concat(), 5, 3, &[[0; 4], [255; 4]]).expect("a project");
            for number in 2..=layers {
                let (mut layer, cels) = project.images[0].blank_layer(None);
                layer.name = names[number % names.len()].into();
                layer.locked = number % 3 == 0;
                project.images[0].insert(number - 1, (layer, cels));
            }
            let first = project.images[0].frames[0].clone();
            for duration_ms in [1, 99, 100, 9_999, 60_000].into_iter().cycle().take(frames - 1) {
                project.images[0].frames.push(Frame { id: FrameId(uuid::Uuid::new_v4()), duration_ms, ..first.clone() });
            }
            for name in names {
                let image = &mut project.images[0];
                image.ranges.push(FrameRange { name: name.into(), from: first.id, to: image.frames[frames / 2].id });
            }
            for number in 2..=images {
                let mut image = project.images[0].clone();
                image.id = ImageId(uuid::Uuid::new_v4());
                image.name = names[number % names.len()].into();
                image.palette.resize(1 + number % LIMITS.palette_entries, [number as u8; 4]);
                image.width *= number as u32;
                let ids: Vec<_> = image.layers.iter().map(|_| LayerId(uuid::Uuid::new_v4())).collect();
                for (layer, id) in image.layers.iter_mut().zip(&ids) {
                    layer.id = *id;
                }
                image.ranges.clear();
                for frame in &mut image.frames {
                    frame.id = FrameId(uuid::Uuid::new_v4());
                    for (cel, id) in frame.cels.iter_mut().zip(&ids) {
                        *cel = Cel { layer_id: *id, pixels: vec![0; cel.pixels.len() * number] };
                    }
                }
                project.images.push(image);
            }
            let room = LIMITS.json_bytes - project.to_json().expect("measure").len();
            let name = project.name.clone();
            for (filler, expected) in [(room - 1, Ok(LIMITS.json_bytes - 1)), (room, Ok(LIMITS.json_bytes)), (room + 1, Err(EditorError::ResourceLimit))] {
                project.name = format!("{name}{}", "x".repeat(filler));
                let before = project.clone();
                assert_eq!(project.to_json().map(|json| json.len()), expected, "the written bytes");
                assert_eq!(project.check_json_size(), expected.map(|_| ()), "the check without writing pixels");
                assert_eq!(project, before, "checking leaves the project as it was");
            }
        }
    }
}
