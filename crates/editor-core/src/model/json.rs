use std::{borrow::Cow, fmt, io, marker::PhantomData};

use serde::{
    Deserialize, Deserializer, Serialize,
    de::{IgnoredAny, MapAccess, SeqAccess, Visitor, value::MapAccessDeserializer},
};

use super::{EditorError, Image, LIMITS, Palette, Project, ProjectId};

const SCHEMA_VERSION: i128 = 2;

#[derive(Deserialize)]
struct Version {
    schema_version: i128,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document<'a> {
    schema_version: i128,
    id: Cow<'a, ProjectId>,
    name: Cow<'a, str>,
    #[serde(rename = "palettes", with = "one")]
    palette: Cow<'a, Palette>,
    #[serde(rename = "images", with = "one")]
    image: Cow<'a, Image>,
}

impl Project {
    pub fn check_json_size_bytes(bytes: usize) -> Result<(), EditorError> {
        if bytes > LIMITS.json_bytes {
            return Err(EditorError::ResourceLimit);
        }
        Ok(())
    }

    pub fn from_json(json: &str) -> Result<Self, EditorError> {
        Self::check_json_size_bytes(json.len())?;
        let Object(version) = serde_json::from_str::<Object<Version>>(json).map_err(|_| EditorError::InvalidJson)?;
        if version.schema_version != SCHEMA_VERSION {
            return Err(EditorError::UnsupportedFormat);
        }
        let Object(document) = serde_json::from_str::<Object<Document>>(json).map_err(|_| EditorError::InvalidJson)?;
        let mut image = document.image.into_owned();
        let palette = document.palette.into_owned();
        super::validate_project(&document.name, &palette.colors)?;
        if image.layers.len() > LIMITS.layers || image.frame.cels.len() > LIMITS.layers {
            return Err(EditorError::ResourceLimit);
        }
        if image.layers.is_empty() || image.layers.len() != image.frame.cels.len() {
            return Err(EditorError::InvalidJson);
        }
        if image.palette_id != palette.id {
            return Err(EditorError::InvalidReference);
        }
        let cels = &mut image.frame.cels;
        for (i, layer) in image.layers.iter().enumerate() {
            super::Layer::validate_name(&layer.name).map_err(|error| if error == EditorError::InvalidLayerName { EditorError::InvalidJson } else { error })?;
            if image.layers[..i].iter().any(|other| other.id == layer.id) {
                return Err(EditorError::InvalidJson);
            }
            let offset = cels[i..].iter().position(|cel| cel.layer_id == layer.id).ok_or(EditorError::InvalidReference)?;
            cels.swap(i, i + offset);
            super::validate_pixels(image.width, image.height, &cels[i].pixels)?;
            for &index in &cels[i].pixels {
                super::palette_entry(&palette.colors, index)?;
            }
        }
        let project = Self { id: document.id.into_owned(), name: document.name.into_owned(), palette, image };
        project.check_json_size()?;
        Ok(project)
    }

    pub fn to_json(&self) -> Result<String, EditorError> {
        let mut output = Vec::new();
        self.write_json(&mut output)?;
        let Ok(json) = String::from_utf8(output) else { unreachable!("serde_json writes valid UTF-8") };
        Ok(json)
    }

    pub(crate) fn check_json_size(&self) -> Result<(), EditorError> {
        self.write_json(io::sink())
    }

    fn write_json(&self, output: impl io::Write) -> Result<(), EditorError> {
        let document = Document {
            schema_version: SCHEMA_VERSION,
            id: Cow::Borrowed(&self.id),
            name: Cow::Borrowed(&self.name),
            palette: Cow::Borrowed(&self.palette),
            image: Cow::Borrowed(&self.image),
        };
        serde_json::to_writer(JsonWriter { output, remaining: LIMITS.json_bytes }, &document).map_err(|_| EditorError::ResourceLimit)
    }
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

struct Object<T>(T);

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

pub(super) fn layer_entries<'de, D: Deserializer<'de>, T: Deserialize<'de>>(deserializer: D) -> Result<Vec<T>, D::Error> {
    deserializer.deserialize_seq(Entries::<Object<T>>(LIMITS.layers, PhantomData)).map(|entries| entries.into_iter().map(|Object(value)| value).collect())
}

struct Entries<T>(usize, PhantomData<T>);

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
        const HEX: &[u8; 16] = b"0123456789ABCDEF";
        let mut text = String::with_capacity(pixels.len() * 2);
        for &pixel in pixels {
            text.push(char::from(HEX[usize::from(pixel >> 4)]));
            text.push(char::from(HEX[usize::from(pixel & 15)]));
        }
        serializer.serialize_str(&text)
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

pub(super) mod one {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer, T: Serialize>(value: &T, serializer: S) -> Result<S::Ok, S::Error> {
        [value].serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>, T: Deserialize<'de>>(deserializer: D) -> Result<T, D::Error> {
        let [super::Object(value)] = <[super::Object<T>; 1]>::deserialize(deserializer)?;
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Cel, LIMITS, Palette};

    #[test]
    fn req_027_decoding_keeps_one_extra_entry_to_detect_oversized_palettes_and_pixels() {
        let colors = r##""#00000000","##.repeat(LIMITS.palette_entries + 1);
        let palette = format!(r##"{{"id":"p","colors":[{colors}"#00000000"]}}"##);
        assert_eq!(
            serde_json::from_str::<Palette>(&palette).expect("decode palette").colors.len(),
            LIMITS.palette_entries + 1,
            "only the first excess color is retained"
        );

        let pixels = "00".repeat(LIMITS.pixels + 2);
        let cel = format!(r#"{{"layer_id":"l","pixels":"{pixels}"}}"#);
        assert_eq!(serde_json::from_str::<Cel>(&cel).expect("decode cel").pixels.len(), LIMITS.pixels + 1, "only the first excess pixel is retained");
    }
}
