use std::{borrow::Cow, collections::HashSet, fmt, io, iter, marker::PhantomData};

use serde::{
    Deserialize, Deserializer, Serialize,
    de::{IgnoredAny, MapAccess, SeqAccess, Visitor, value::MapAccessDeserializer},
};
use serde_json::ser::{CompactFormatter, Formatter, Serializer};
use uuid::Uuid;

use super::{
    Cel, EditorError, Image, LIMITS, Layer, LayerId, Project, ProjectId, Tilemap, Tileset,
    tilemap::{Rows, numbers_in_order},
};

pub(super) const SCHEMA_VERSION: i128 = 5;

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
    #[serde(deserialize_with = "owned::<{ LIMITS.images }, _, _>")]
    images: Cow<'a, [Image]>,
    #[serde(deserialize_with = "owned::<{ LIMITS.maps }, _, _>")]
    maps: Cow<'a, [Tilemap]>,
}

impl Project {
    pub const MAX_JSON_BYTES: usize = LIMITS.json_bytes;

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
        let mut project = Self { id: document.id, name: document.name.into_owned(), images: document.images.into_owned(), maps: document.maps.into_owned() };
        let Self { images, maps, .. } = &mut project;
        if images.len() > LIMITS.images || maps.len() > LIMITS.maps {
            return Err(EditorError::ResourceLimit);
        }
        for image in images.iter() {
            image.check_counts()?;
        }
        for map in maps.iter() {
            check_layer_counts(&map.layers, iter::once(map.cells.len()))?;
        }
        if has_repeats(images.iter().map(|image| image.id.0).chain(maps.iter().map(|map| map.id.0)))
            || has_repeats(images.iter().flat_map(|image| &image.layers).chain(maps.iter().flat_map(|map| &map.layers)).map(|layer| layer.id.0))
            || has_repeats(images.iter().flat_map(|image| &image.frames).map(|frame| frame.id.0))
        {
            return Err(EditorError::InvalidJson);
        }
        for image in images.iter_mut() {
            image.check_contents_and_order_cels()?;
        }
        if numbers_in_order(images.iter())?.windows(2).any(|pair| pair[0].end > pair[1].start) {
            return Err(EditorError::InvalidReference);
        }
        for map in maps {
            map.check_contents_and_order_cells(images)?;
        }
        project.json_room()?;
        Ok(project)
    }

    pub fn to_json(&self) -> Result<String, EditorError> {
        let mut output = Vec::new();
        self.write_json(&mut output, LIMITS.json_bytes)?;
        let Ok(json) = String::from_utf8(output) else { unreachable!("serde_json writes valid UTF-8") };
        Ok(json)
    }

    pub(crate) fn json_room(&mut self) -> Result<usize, EditorError> {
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

    fn write_json(&self, output: impl io::Write, remaining: usize) -> Result<usize, EditorError> {
        let document = Document {
            schema_version: SCHEMA_VERSION,
            id: self.id,
            name: Cow::Borrowed(&self.name),
            images: Cow::Borrowed(&self.images),
            maps: Cow::Borrowed(&self.maps),
        };
        let lines = EntryLines { is_key: false, is_listed: false, arrays: Vec::new() };
        let mut serializer = Serializer::with_formatter(JsonWriter { output, remaining }, lines);
        document.serialize(&mut serializer).map_err(|_| EditorError::ResourceLimit)?;
        Ok(serializer.into_inner().remaining)
    }
}

impl Image {
    fn take_colors_and_cels(&mut self) -> (Vec<[u8; 4]>, Vec<Vec<Cel>>) {
        (std::mem::take(&mut self.palette), self.frames.iter_mut().map(|frame| std::mem::take(&mut frame.cels)).collect())
    }

    fn check_counts(&self) -> Result<(), EditorError> {
        if self.frames.len() > LIMITS.frames {
            return Err(EditorError::ResourceLimit);
        }
        check_layer_counts(&self.layers, self.frames.iter().map(|frame| frame.cels.len()))?;
        if self.frames.is_empty() {
            return Err(EditorError::InvalidJson);
        }
        Ok(())
    }

    fn check_contents_and_order_cels(&mut self) -> Result<(), EditorError> {
        super::validate_palette(&self.palette)?;
        self.frames.iter().try_for_each(|frame| super::Frame::validate_duration(frame.duration_ms))?;
        check_names(&self.name, &self.layers)?;
        for (index, range) in self.ranges.iter().enumerate() {
            self.check_range_at(index, range).map_err(in_json)?;
        }
        for frame in &mut self.frames {
            order_by_layer(&self.layers, &mut frame.cels, |cel| cel.layer_id)?;
            for Cel { pixels, .. } in &frame.cels {
                super::validate_pixels(self.width, self.height, pixels)?;
                for &index in pixels {
                    super::palette_entry(&self.palette, index)?;
                }
            }
        }
        Ok(())
    }
}

impl Tilemap {
    fn check_contents_and_order_cells(&mut self, images: &[Image]) -> Result<(), EditorError> {
        Self::check_size((self.width, self.height), self.tile_size()).map_err(|rejection| rejection.error)?;
        check_names(&self.name, &self.layers)?;
        order_by_layer(&self.layers, &mut self.cells, |cells| cells.layer_id)?;
        let check = self.tile_checker(images)?;
        for Rows { width, tiles } in self.cells.iter().map(|cells| &cells.rows) {
            if *width != self.width || tiles.len() != (self.width * self.height) as usize {
                return Err(EditorError::InvalidDimensions);
            }
            tiles.iter().copied().try_for_each(&check)?;
        }
        Ok(())
    }
}

fn check_layer_counts(layers: &[Layer], mut per_layer: impl Iterator<Item = usize> + Clone) -> Result<(), EditorError> {
    if layers.len() > LIMITS.layers || per_layer.clone().any(|count| count > LIMITS.layers) {
        return Err(EditorError::ResourceLimit);
    }
    if layers.is_empty() || per_layer.any(|count| count != layers.len()) {
        return Err(EditorError::InvalidJson);
    }
    Ok(())
}

fn check_names(name: &str, layers: &[Layer]) -> Result<(), EditorError> {
    iter::once(name).chain(layers.iter().map(|layer| layer.name.as_str())).try_for_each(Layer::validate_name).map_err(in_json)
}

fn in_json(error: EditorError) -> EditorError {
    match error {
        EditorError::InvalidLayerName | EditorError::InvalidInput => EditorError::InvalidJson,
        _ => error,
    }
}

fn order_by_layer<T>(layers: &[Layer], entries: &mut [T], layer_id: impl Fn(&T) -> LayerId) -> Result<(), EditorError> {
    for (i, layer) in layers.iter().enumerate() {
        let offset = entries[i..].iter().position(|entry| layer_id(entry) == layer.id).ok_or(EditorError::InvalidReference)?;
        entries.swap(i, i + offset);
    }
    Ok(())
}

struct EntryLines {
    is_key: bool,
    is_listed: bool,
    arrays: Vec<bool>,
}

impl Formatter for EntryLines {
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
            self.is_listed = matches!(fragment, "frames" | "rows");
        }
        CompactFormatter.write_string_fragment(writer, fragment)
    }

    fn begin_array<W: io::Write + ?Sized>(&mut self, writer: &mut W) -> io::Result<()> {
        self.arrays.push(std::mem::take(&mut self.is_listed));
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

fn owned<'de, const LIMIT: usize, D: Deserializer<'de>, T: Deserialize<'de> + Clone>(deserializer: D) -> Result<Cow<'static, [T]>, D::Error> {
    entries::<LIMIT, _, _>(deserializer).map(Cow::Owned)
}

pub(super) fn tiles<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Tileset>, D::Error> {
    Ok(Option::deserialize(deserializer)?.map(|Object(tiles)| tiles))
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
        write!(formatter, "an array of at most {} entries", self.0)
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
        serializer.collect_seq(colors.iter().map(hex))
    }

    pub(crate) fn serialize_packed<S: Serializer>(colors: &[u32], serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(colors.iter().map(|color| hex(&color.to_be_bytes())))
    }

    pub(crate) fn serialize_one<S: Serializer>(color: &[u8; 4], serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&hex(color))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<[u8; 4]>, D::Error> {
        deserializer.deserialize_seq(Entries::<String>(LIMITS.palette_entries, PhantomData))?.iter().map(|color| parse(color)).collect()
    }

    pub(crate) fn deserialize_one<'de, D: Deserializer<'de>>(deserializer: D) -> Result<[u8; 4], D::Error> {
        parse(&String::deserialize(deserializer)?)
    }

    fn hex(&rgba: &[u8; 4]) -> String {
        format!("#{:08X}", u32::from_be_bytes(rgba))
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
    use super::super::{Cel, EditorError, Frame, FrameId, FrameRange, ImageId, LIMITS, LayerId, LayerStack, NewMap, Project, Tilemap};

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
            let mut project = Project::with_image(&names.concat(), 5, 3, &[[0; 4], [255; 4]]);
            for number in 2..=layers {
                let (mut layer, cels) = project.images[0].blank_layer(None, None).expect("a layer");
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
            for number in 0..layers {
                let map = NewMap { name: names[number % names.len()], width: 7, height: 1 + number as u32, tile_size: (1, 1), id: None, layer: None };
                let mut map = Tilemap::new(map).expect("a map");
                for (tile, digits) in map.cells[0].rows.tiles.iter_mut().zip((0..=9).cycle()) {
                    *tile = 10_u32.pow(digits) - 1;
                }
                project.maps.push(map);
            }
            let room = LIMITS.json_bytes - project.to_json().expect("measure").len();
            let name = project.name.clone();
            for (filler, expected) in [(room - 1, Ok(LIMITS.json_bytes - 1)), (room, Ok(LIMITS.json_bytes)), (room + 1, Err(EditorError::ResourceLimit))] {
                project.name = format!("{name}{}", "x".repeat(filler));
                let before = project.clone();
                assert_eq!(project.to_json().map(|json| json.len()), expected, "the written bytes");
                assert_eq!(project.json_room(), expected.map(|bytes| LIMITS.json_bytes - bytes), "the room without writing pixels");
                assert_eq!(project, before, "checking leaves the project as it was");
            }
        }
    }
}
