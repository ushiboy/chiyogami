use std::{borrow::Cow, fmt, io, marker::PhantomData};

use serde::{
    Deserialize, Deserializer, Serialize,
    de::{IgnoredAny, MapAccess, SeqAccess, Visitor, value::MapAccessDeserializer},
};

use super::{EditorError, Image, LIMITS, Palette, Project, ProjectId};

const SCHEMA_VERSION: i128 = 1;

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
    pub fn from_json(json: &str) -> Result<Self, EditorError> {
        if json.len() > LIMITS.json_bytes {
            return Err(EditorError::ResourceLimit);
        }
        let Object(version) = serde_json::from_str::<Object<Version>>(json).map_err(|_| EditorError::InvalidJson)?;
        if version.schema_version != SCHEMA_VERSION {
            return Err(EditorError::UnsupportedFormat);
        }
        let Object(document) = serde_json::from_str::<Object<Document>>(json).map_err(|_| EditorError::InvalidJson)?;
        let image = document.image.into_owned();
        let palette = document.palette.into_owned();
        super::validate_project(&document.name, &palette.colors)?;
        let cel = &image.frame.cel;
        if image.palette_id != palette.id || cel.layer_id != image.layer.id {
            return Err(EditorError::InvalidReference);
        }
        super::validate_pixels(image.width, image.height, &cel.pixels)?;
        for &index in &cel.pixels {
            super::palette_entry(&palette.colors, index)?;
        }
        Ok(Self { id: document.id.into_owned(), name: document.name.into_owned(), palette, image })
    }

    pub fn to_json(&self) -> Result<String, EditorError> {
        let document = Document {
            schema_version: SCHEMA_VERSION,
            id: Cow::Borrowed(&self.id),
            name: Cow::Borrowed(&self.name),
            palette: Cow::Borrowed(&self.palette),
            image: Cow::Borrowed(&self.image),
        };
        let mut output = JsonBuffer(Vec::new());
        serde_json::to_writer(&mut output, &document).map_err(|_| EditorError::ResourceLimit)?;
        let Ok(json) = String::from_utf8(output.0) else { unreachable!("serde_json writes valid UTF-8") };
        Ok(json)
    }
}

struct JsonBuffer(Vec<u8>);

impl io::Write for JsonBuffer {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > LIMITS.json_bytes - self.0.len() {
            return Err(io::ErrorKind::WriteZero.into());
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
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

struct Entries<T> {
    limit: usize,
    item: PhantomData<T>,
}

impl<'de, T: Deserialize<'de>> Visitor<'de> for Entries<T> {
    type Value = Vec<T>;

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(formatter, "at most {} entries", self.limit)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Vec<T>, A::Error> {
        let mut values = Vec::new();
        while values.len() <= self.limit {
            let Some(value) = seq.next_element()? else { return Ok(values) };
            values.push(value);
        }
        while seq.next_element::<IgnoredAny>()?.is_some() {}
        Ok(values)
    }
}

pub(super) fn pixels<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
    deserializer.deserialize_seq(Entries { limit: LIMITS.pixels, item: PhantomData })
}

pub(super) mod colors {
    use serde::{Deserializer, Serializer, de::Error};

    use super::{Entries, LIMITS, PhantomData};

    pub fn serialize<S: Serializer>(colors: &[[u8; 4]], serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(colors.iter().map(|&rgba| format!("#{:08X}", u32::from_be_bytes(rgba))))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<[u8; 4]>, D::Error> {
        deserializer
            .deserialize_seq(Entries::<String> { limit: LIMITS.palette_entries, item: PhantomData })?
            .into_iter()
            .map(|color| {
                let hex = color
                    .strip_prefix('#')
                    .filter(|hex| hex.len() == 8 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
                    .ok_or_else(|| D::Error::custom("expected #RRGGBBAA"))?;
                u32::from_str_radix(hex, 16).map(u32::to_be_bytes).map_err(D::Error::custom)
            })
            .collect()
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
    fn json_array_decoding_keeps_one_extra_entry_to_detect_oversized_palettes_and_pixels() {
        let colors = r##""#00000000","##.repeat(LIMITS.palette_entries + 1);
        let palette = format!(r##"{{"id":"p","colors":[{colors}"#00000000"]}}"##);
        assert_eq!(
            serde_json::from_str::<Palette>(&palette).expect("decode palette").colors.len(),
            LIMITS.palette_entries + 1,
            "only the first excess color is retained"
        );

        let pixels = "0,".repeat(LIMITS.pixels + 1);
        let cel = format!(r#"{{"layer_id":"l","pixels":[{pixels}0]}}"#);
        assert_eq!(serde_json::from_str::<Cel>(&cel).expect("decode cel").pixels.len(), LIMITS.pixels + 1, "only the first excess pixel is retained");
    }
}
