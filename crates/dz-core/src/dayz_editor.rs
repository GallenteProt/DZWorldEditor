//! Import and export of DayZ Object Spawner JSON (`cfggameplay.json`) and DayZ Editor (`.dze`)
//! object files.
//!
//! Verified against `P:\scripts\3_Game\ObjectSpawner.c` and `P:\scripts\1_Core\proto\EnMath3D.c`:
//! - `ObjectSpawnerJson` has `{ "Objects": [ { "name", "pos": [x, y, z], "ypr": [yaw, pitch, roll],
//!   "scale": 1.0, "enableCEPersistency": false } ] }`.
//! - `ObjectSpawnerHandler::SpawnObject` accepts raw P3D paths (`CreateStaticObjectUsingP3D`)
//!   **only** under `DZ\plants*` and `DZ\rocks*`; all other objects are spawned via
//!   `CreateObjectEx` using their `CfgVehicles` class name.
//! - DayZ Editor `.dze` (JSON) has `{ "MapName": "...", "EditorObjects": [ { "Type", "Position",
//!   "Orientation", "Scale", "Flags" } ] }`.
//! - Both formats store the in-game model origin `[x, y, z]` (with `y` relative to sea level)
//!   and `[yaw, pitch, roll]` in degrees where `yaw` matches editor yaw while `pitch` and `roll`
//!   have opposite sign to `crate::objects::rotation`.
use crate::assets::AssetIndex;
use crate::mission::classes::{guess_stem, ClassIndex};
use crate::mission::gen::proxy_class;
use crate::model_info::ModelDb;
use crate::objects::{FLAG_ABSOLUTE, ModelRef, Obj, ObjectStore};
use crate::world::World;
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

/// Output format for DayZ object files.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum DayzObjectFormat {
    /// Vanilla `cfggameplay.json` Object Spawner (`{ "Objects": [...] }`).
    #[default]
    ObjectSpawnerJson,
    /// DayZ Editor `.dze` JSON (`{ "MapName": "...", "EditorObjects": [...] }`).
    Dze,
}

impl DayzObjectFormat {
    pub fn extension(self) -> &'static str {
        match self {
            DayzObjectFormat::ObjectSpawnerJson => "json",
            DayzObjectFormat::Dze => "dze",
        }
    }
}

/// Vanilla `ObjectSpawner.c` `VALID_PATHS` that `CreateStaticObjectUsingP3D` allows.
fn valid_spawner_p3d_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase().replace('/', "\\");
    ["dz\\plants", "dz\\rocks"].iter().any(|p| lower.contains(p))
}

#[derive(Serialize, Deserialize, Debug)]
struct SpawnerFile {
    #[serde(rename = "Objects")]
    objects: Vec<SpawnerItem>,
}

#[derive(Serialize, Deserialize, Debug)]
struct SpawnerItem {
    name: String,
    pos: [f32; 3],
    ypr: [f32; 3],
    scale: f32,
    #[serde(rename = "enableCEPersistency")]
    enable_ce_persistency: bool,
}

#[derive(Serialize, Deserialize, Debug)]
struct DzeFile {
    #[serde(rename = "MapName")]
    map_name: String,
    #[serde(rename = "CameraPosition")]
    camera_position: [f32; 3],
    #[serde(rename = "EditorObjects")]
    editor_objects: Vec<DzeObject>,
    #[serde(rename = "EditorDeletedObjects")]
    editor_deleted_objects: Vec<Value>,
}

#[derive(Serialize, Deserialize, Debug)]
struct DzeObject {
    #[serde(rename = "Type")]
    kind: String,
    #[serde(rename = "DisplayName")]
    display_name: String,
    #[serde(rename = "Position")]
    position: [f32; 3],
    #[serde(rename = "Orientation")]
    orientation: [f32; 3],
    #[serde(rename = "Scale")]
    scale: f32,
    #[serde(rename = "Flags")]
    flags: i32,
}

/// Parses a 3-float vector from either a JSON array `[x, y, z]` or a space-separated string `"x y z"`.
fn parse_vec3(v: Option<&Value>) -> Option<[f32; 3]> {
    let values = match v? {
        Value::Array(values) if values.len() == 3 => [
            values[0].as_f64()? as f32, values[1].as_f64()? as f32, values[2].as_f64()? as f32,
        ],
        Value::String(text) => {
            let mut fields = text.split_whitespace();
            let vector = [fields.next()?.parse().ok()?, fields.next()?.parse().ok()?, fields.next()?.parse().ok()?];
            if fields.next().is_some() { return None; }
            vector
        }
        _ => return None,
    };
    values.iter().all(|v| v.is_finite()).then_some(values)
}

/// Resolves a class name or P3D path to a normalised model path in the project.
fn resolve_model(name: &str, assets: &AssetIndex, classes: Option<&ClassIndex>) -> Option<String> {
    let raw = name.trim();
    if raw.is_empty() {
        return None;
    }
    if raw.contains('\\') || raw.contains('/') {
        let norm = ObjectStore::normalize_path(raw);
        // A full path identifies the model even when the work drive does not contain it.
        // Resolving by stem could replace a modded model with a vanilla namesake.
        if norm.is_empty() || norm.split('\\').any(|part| part == ".." || part.contains(':')) {
            return None;
        }
        return Some(if norm.ends_with(".p3d") { norm } else { format!("{norm}.p3d") });
    }
    if raw.to_ascii_lowercase().ends_with(".p3d") {
        return assets.resolve(raw).map(str::to_string).or_else(|| {
            let norm = ObjectStore::normalize_path(raw);
            (!norm.is_empty()).then_some(norm)
        });
    }
    if let Some(m) = classes.and_then(|c| c.model_of(raw)) {
        return Some(m);
    }
    // Strip BuilderItems (`bldr_`) as well as vanilla `Land_`/`StaticObj_`/`_DE`.
    let stripped = raw.strip_prefix("bldr_").or_else(|| raw.strip_prefix("BLDR_")).unwrap_or(raw);
    let stem = guess_stem(stripped);
    assets.resolve(&stem).or_else(|| assets.resolve(raw)).map(str::to_string)
}

/// Chooses the best DayZ name (class name or P3D path) for exporting a model.
pub fn export_name(model_path: &str, format: DayzObjectFormat, classes: Option<&ClassIndex>) -> String {
    if let Some(cls) = classes.and_then(|c| c.classes_for_model(model_path, false).into_iter().next()) {
        return cls;
    }
    if format == DayzObjectFormat::ObjectSpawnerJson && valid_spawner_p3d_path(model_path) {
        let p = model_path.replace('/', "\\");
        // `ObjectSpawnerHandler::ValidatePath` checks uppercase `"DZ\\plants"` / `"DZ\\rocks"`.
        if let Some(rest) = p.strip_prefix("dz\\") {
            return format!("DZ\\{rest}");
        }
        return p;
    }
    proxy_class(model_path)
}

/// Converts DayZ `[x, y, z]` and `[yaw, pitch, roll]` into an editor `Obj`.
fn from_dayz_transform(pos: [f32; 3], ypr: [f32; 3], scale: f32, model: u32, w: &World, db: &ModelDb) -> Obj {
    let scale = if scale > 0.0 && scale.is_finite() { scale } else { 1.0 };
    let mut object = Obj { x: 0.0, z: 0.0, elevation: 0.0, yaw: ypr[0], pitch: -ypr[1], roll: -ypr[2], scale, model, flags: 0 };
    // DayZ and WRP use the binarized model's pivot. The project stores the
    // source model's origin, so export would otherwise apply the offset twice.
    let center = db.get(w.objects.model_path(&object)).center;
    let matrix = crate::export::object_matrix(&object, center, 0.0);
    object.x = pos[0] - matrix[9];
    object.z = pos[2] - matrix[11];
    object.elevation = pos[1] - matrix[10] + w.meta.sea_level - w.height.sample(object.x, object.z);
    object
}

/// Converts an editor `Obj` into DayZ `[x, y, z]` and `[yaw, pitch, roll]`.
pub fn to_dayz_transform(o: &Obj, w: &World, db: &ModelDb) -> ([f32; 3], [f32; 3]) {
    let y = ObjectStore::origin_y(o, &w.height) - w.meta.sea_level;
    let matrix = crate::export::object_matrix(o, db.get(w.objects.model_path(o)).center, y);
    let clean = |v: f32| if v == 0.0 { 0.0 } else { v };
    ([clean(matrix[9]), clean(matrix[10]), clean(matrix[11])], [clean(o.yaw), clean(-o.pitch), clean(-o.roll)])
}

/// The bytes of a DayZ Editor `.dze` with the placements of one layer, for checks run
/// without a window.
pub fn export_layer_dze(w: &World, db: &ModelDb, layer: u16) -> Result<Vec<u8>> {
    let objects: Vec<&Obj> = w.objects.iter().filter(|(_, o)| o.layer() == layer).map(|(_, o)| o).collect();
    Ok(write_dayz_objects(w, &objects, DayzObjectFormat::Dze, false, None, db)?.into_bytes())
}

/// Model, position and orientation of each placement a `.dze` holds, without touching a world.
pub fn read_placements(bytes: &[u8]) -> Result<Vec<(String, [f32; 3], [f32; 3])>> {
    let mapping = mapping_root(bytes)?;
    Ok(mapping
        .objects
        .into_iter()
        .filter(|item| !item.editor_only && !item.broken)
        .map(|item| (item.model.unwrap_or_default(), item.pos, item.ypr))
        .collect())
}

#[derive(Default)]
struct Mapping {
    objects: Vec<Placement>,
    deletions: usize,
}

struct Placement {
    name: String,
    model: Option<String>,
    pos: [f32; 3],
    ypr: [f32; 3],
    scale: f32,
    editor_only: bool,
    has_runtime_data: bool,
    /// The file stores a `NaN` or infinite position, orientation or scale: the placement is
    /// skipped instead of stopping the import.
    broken: bool,
}

// FileSerializer layout from Dabs Framework's EditorSaveData, EditorObjectData,
// EditorDeletedObjectData and EditorCameraTrackData. C13_Mods documents both vector encodings.
const BIN_MAGIC: &[u8] = b"\x0c\0\0\0EditorBinned";

struct BinCursor<'a> {
    bytes: &'a [u8],
    pos: usize,
    counted_vectors: bool,
}

impl<'a> BinCursor<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.pos.checked_add(n).context("DZE offset overflow")?;
        let data = self.bytes.get(self.pos..end)
            .with_context(|| format!("Truncated DZE at byte {}", self.pos))?;
        self.pos = end;
        Ok(data)
    }

    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into()?))
    }

    fn f32(&mut self) -> Result<f32> {
        let value = f32::from_bits(self.u32()?);
        anyhow::ensure!(value.is_finite(), "Non-finite DZE float");
        Ok(value)
    }

    /// A float of a placement transform. DayZ Editor writes a broken transform now and then
    /// (`NaN` in the position of an object nobody moved), and one such entry must not stop the
    /// rest of the file from importing: the value is returned as it is and the placement is
    /// skipped later.
    fn f32_loose(&mut self) -> Result<f32> {
        Ok(f32::from_bits(self.u32()?))
    }

    fn boolean(&mut self) -> Result<bool> {
        match self.u32()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => bail!("Invalid DZE boolean at byte {}", self.pos - 4),
        }
    }

    fn count(&mut self, min_record_size: usize, name: &str) -> Result<usize> {
        let count = self.u32()? as usize;
        anyhow::ensure!(count <= (self.bytes.len() - self.pos) / min_record_size, "Invalid DZE {name} count: {count}");
        Ok(count)
    }

    fn string(&mut self) -> Result<&'a str> {
        let n = self.u32()? as usize;
        std::str::from_utf8(self.take(n)?).context("Invalid UTF-8 in DZE string")
    }

    fn vector(&mut self) -> Result<[f32; 3]> {
        if self.counted_vectors {
            anyhow::ensure!(self.u32()? == 3, "Invalid DZE vector size");
        }
        Ok([self.f32()?, self.f32()?, self.f32()?])
    }

    /// The position and orientation of a placement, or `None` when the file carries a broken
    /// (`NaN` or infinite) one. The bytes are still consumed, so the entries after it are read
    /// in the right place.
    fn transform_vector(&mut self) -> Result<Option<[f32; 3]>> {
        if self.counted_vectors {
            anyhow::ensure!(self.u32()? == 3, "Invalid DZE vector size");
        }
        let v = [self.f32_loose()?, self.f32_loose()?, self.f32_loose()?];
        Ok(v.iter().all(|c| c.is_finite()).then_some(v))
    }

    fn parameter(&mut self) -> Result<()> {
        let key = self.string()?;
        let kind = self.string()?;
        let (arity, types) = kind.strip_prefix("SerializableParam")
            .and_then(|kind| kind.strip_suffix('>'))
            .and_then(|kind| kind.split_once('<'))
            .context("Unsupported DZE parameter declaration")?;
        let arity = arity.parse::<usize>()?;
        anyhow::ensure!((1..=8).contains(&arity) && types.split(',').count() == arity,
            "Invalid DZE parameter {key}: {kind}");
        for ty in types.split(',').map(str::trim) {
            match ty {
                "string" => { self.string()?; }
                "int" => { self.u32()?; }
                "float" => { self.f32()?; }
                "bool" => { self.boolean()?; }
                "vector" => { self.vector()?; }
                _ => bail!("Unsupported DZE parameter {key}: {kind}"),
            }
        }
        Ok(())
    }

    fn object(&mut self, version: u32, depth: u8) -> Result<Placement> {
        anyhow::ensure!(depth <= 32, "DZE attachments nested too deeply");
        let name = self.string()?.to_owned();
        self.string()?; // DisplayName
        let pos = self.transform_vector()?;
        let ypr = self.transform_vector()?;
        let scale = self.f32_loose()?;
        let broken = pos.is_none() || ypr.is_none() || !scale.is_finite() || scale <= 0.0;
        let (pos, ypr, scale) = (pos.unwrap_or([0.0; 3]), ypr.unwrap_or([0.0; 3]), if scale.is_finite() { scale } else { 1.0 });
        self.u32()?; // Flags control editor overlays, independent of EditorOnly.
        let mut has_runtime_data = false;
        if (2..8).contains(&version) {
            let count = self.count(4, "legacy attachment")?;
            has_runtime_data |= count > 0;
            for _ in 0..count {
                self.string()?;
            }
        }
        if version >= 2 {
            let count = self.count(8, "parameter")?;
            has_runtime_data |= count > 0;
            for _ in 0..count {
                self.parameter()?;
            }
        }
        let editor_only = if version >= 3 {
            let editor_only = self.boolean()?;
            self.boolean()?; // Locked in DayZ Editor
            self.boolean()?; // AllowDamage
            has_runtime_data |= self.boolean()?; // Simulate
            editor_only
        } else {
            false
        };
        let model = if version >= 5 {
            Some(self.string()?.to_owned())
        } else {
            None
        };
        if version >= 8 {
            let count = self.count(44, "attachment slot")?;
            has_runtime_data |= count > 0;
            for _ in 0..count {
                self.u32()?; // inventory slot ID
                self.object(version, depth + 1)?;
            }
        }

        Ok(Placement { name, model, pos, ypr, scale, editor_only, has_runtime_data, broken })
    }
}

fn decode_binary(bytes: &[u8], version: u32, counted_vectors: bool) -> Result<Mapping> {
    let mut cursor = BinCursor { bytes, pos: BIN_MAGIC.len() + 4, counted_vectors };
    cursor.string()?; // MapName
    cursor.vector()?; // CameraPosition
    if version >= 7 {
        cursor.string()?; // AuthorId
        let credits = cursor.count(4, "credit")?;
        for _ in 0..credits {
            cursor.string()?;
        }
        cursor.take(8)?; // LastModified and CreationDate
    }

    let count = cursor.count(40, "placement")?;
    let mut objects = Vec::new();
    for index in 0..count {
        objects.push(cursor.object(version, 0).with_context(|| format!("DZE placement {}", index + 1))?);
    }

    let deletions = cursor.count(16, "deletion")?;
    for _ in 0..deletions {
        if version != 6 && version != 7 {
            cursor.string()?; // Type was absent in saved versions 6 and 7.
        }
        cursor.vector()?;
        cursor.u32()?; // Flags
        if version >= 6 {
            cursor.string()?; // ModelName
        }
    }

    if version >= 6 {
        let tracks = cursor.count(44, "camera track")?;
        for _ in 0..tracks {
            cursor.object(version, 0)?;
            cursor.f32()?; // Time
        }
    }
    anyhow::ensure!(cursor.pos == bytes.len(), "Unexpected DZE data at byte {}", cursor.pos);
    Ok(Mapping { objects, deletions })
}

fn mapping_root(bytes: &[u8]) -> Result<Mapping> {
    if let Some(data) = bytes.strip_prefix(BIN_MAGIC) {
        let version = u32::from_le_bytes(data.get(..4).context("Missing binary DZE version")?.try_into()?);
        anyhow::ensure!((1..=8).contains(&version), "Unsupported EditorBinned DZE version {version}");
        return match (decode_binary(bytes, version, true), decode_binary(bytes, version, false)) {
            (Ok(mapping), Err(_)) | (Err(_), Ok(mapping)) => Ok(mapping),
            (Ok(_), Ok(_)) => bail!("Ambiguous vector encoding in EditorBinned DZE v{version}"),
            (Err(counted), Err(raw)) => bail!("Invalid EditorBinned DZE v{version}: {counted:#} (raw vectors: {raw:#})"),
        };
    }

    let text = std::str::from_utf8(bytes).context("Expected JSON UTF-8 or EditorBinned DZE")?;
    let root: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).context("Invalid JSON")?;
    let (arr, editor) = if let Some(arr) = root.get("Objects").and_then(Value::as_array) {
        (arr, false)
    } else if let Some(arr) = root.get("EditorObjects").and_then(Value::as_array) {
        (arr, true)
    } else {
        bail!("File has neither an \"Objects\" (Object Spawner) nor an \"EditorObjects\" (DayZ Editor) list");
    };
    let (name, pos, orient, scale) = if editor {
        ("Type", "Position", "Orientation", "Scale")
    } else {
        ("name", "pos", "ypr", "scale")
    };

    let mut mapping = Mapping::default();
    for (index, item) in arr.iter().enumerate() {
        let parse = || -> Result<Placement> {
            let editor_only = editor && item.get("EditorOnly").and_then(Value::as_bool).unwrap_or(false);
            if editor_only {
                // Editor helper entries need not contain a placeable model or transform.
                return Ok(Placement { name: String::new(), model: None, pos: [0.0; 3], ypr: [0.0; 3],
                    scale: 1.0, editor_only, has_runtime_data: false, broken: false });
            }
            let name = item.get(name).and_then(Value::as_str).context("Missing mapping object name")?.to_owned();
            let pos = parse_vec3(item.get(pos)).context("Invalid mapping object position")?;
            let ypr = if item.get(orient).is_some() {
                parse_vec3(item.get(orient)).context("Invalid mapping object orientation")?
            } else {
                [0.0; 3]
            };
            let scale = item.get(scale).map(|v| v.as_f64().context("Invalid mapping object scale"))
                .transpose()?.unwrap_or(1.0) as f32;
            let model = editor.then(|| item.get("Model").and_then(Value::as_str).map(str::to_owned)).flatten();
            let enabled = |key| item.get(key).and_then(Value::as_bool).unwrap_or(false);
            let populated = |key| match item.get(key) {
                Some(Value::Array(values)) => !values.is_empty(),
                Some(Value::Object(values)) => !values.is_empty(),
                _ => false,
            };
            let has_runtime_data = if editor {
                enabled("Simulate") || ["Attachments", "AttachmentMap", "Parameters"].into_iter().any(populated)
            } else {
                enabled("enableCEPersistency")
            };
            let broken = ![pos, ypr].into_iter().flatten().all(f32::is_finite) || !scale.is_finite() || scale <= 0.0;
            Ok(Placement { name, model, pos, ypr, scale, editor_only, has_runtime_data, broken })
        };
        mapping.objects.push(parse().with_context(|| format!("Mapping object {}", index + 1))?);
    }
    if editor {
        // Dabs Framework uses EditorHiddenObjects. Older JSON exporters use EditorDeletedObjects.
        mapping.deletions = ["EditorHiddenObjects", "EditorDeletedObjects"].into_iter()
            .filter_map(|key| root.get(key).and_then(Value::as_array).map(Vec::len))
            .max().unwrap_or(0);
    }
    Ok(mapping)
}

#[derive(Default)]
pub struct MappingImport {
    pub objects: Vec<Obj>,
    pub unresolved: Vec<String>,
    pub ignored_deletions: usize,
    pub editor_only: usize,
    pub static_only: usize,
    /// Placements whose transform in the file was `NaN` or infinite, so they were left out.
    pub broken: usize,
}

impl MappingImport {
    pub fn missing_files(&self, world: &World, db: &crate::model_info::ModelDb) -> Vec<String> {
        self.objects.iter().map(|object| world.objects.model_path(object))
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter().filter(|path| !db.file(path).is_file())
            .map(|path| format!("Model file unavailable on the work drive: {path}"))
            .collect()
    }

    pub fn add_layer(self, world: &mut World, name: &str) {
        if self.objects.is_empty() {
            return;
        }
        let layer = world.add_object_layer(name);
        for mut object in self.objects {
            object.set_layer(layer);
            world.objects.insert(object);
        }
    }

    pub fn warnings(&self) -> impl Iterator<Item = String> + '_ {
        let counts = [
            (self.ignored_deletions, "DZE deletions ignored; original world objects were left alone"),
            (self.editor_only, "EditorOnly entries skipped"),
            (self.static_only, "objects imported as static models without attachments, parameters, simulation or persistence"),
            (self.broken, "placements skipped: the file stores a broken position, orientation or scale"),
        ];
        counts.into_iter().filter(|(count, _)| *count > 0)
            .map(|(count, note)| format!("{count} {note}"))
            .chain(self.unresolved.iter().map(|name| format!("Unresolved model: {name}")))
    }
}

/// Keeps the exact placements already present on a linked layer, then uses its
/// remaining slots for changed objects. The returned edits can be undone.
pub fn sync_linked_layer(
    world: &mut World,
    layer: u16,
    models: &[ModelRef],
    placements: Vec<Obj>,
) -> Vec<(u32, Option<Obj>, Option<Obj>)> {
    let key = |o: &Obj| {
        let bits = |v: f32| if v == 0.0 { 0 } else { v.to_bits() };
        [o.model, bits(o.x), bits(o.z), bits(o.elevation), bits(o.yaw), bits(o.pitch), bits(o.roll), bits(o.scale), o.flags]
    };
    let mut old = BTreeMap::new();
    let mut identical: HashMap<_, Vec<_>> = HashMap::new();
    for (id, object) in world.objects.iter().filter(|(_, o)| o.layer() == layer) {
        old.insert(id, *object);
        identical.entry(key(object)).or_default().push(id);
    }

    let mut remap = HashMap::new();
    let mut changed = Vec::new();
    for mut object in placements {
        object.model = *remap.entry(object.model)
            .or_insert_with(|| world.objects.intern(&models[object.model as usize].path));
        object.set_layer(layer);
        if let Some(id) = identical.get_mut(&key(&object)).and_then(Vec::pop) {
            old.remove(&id);
        } else {
            changed.push(object);
        }
    }

    let mut edits = Vec::new();
    let mut old = old.into_iter();
    for object in changed {
        if let Some((id, previous)) = old.next() {
            world.objects.update(id, object);
            edits.push((id, Some(previous), Some(object)));
        } else {
            let id = world.objects.insert(object);
            edits.push((id, None, Some(object)));
        }
    }
    for (id, previous) in old {
        world.objects.remove(id);
        edits.push((id, Some(previous), None));
    }
    edits
}

/// Imports placements without applying deletions from the source world.
pub fn parse_dayz_objects(bytes: &[u8], w: &mut World, assets: &AssetIndex, classes: Option<&ClassIndex>, db: &ModelDb) -> Result<MappingImport> {
    import_placements(mapping_root(bytes)?, w, assets, classes, None, db)
}

/// Reads a linked snapshot at fixed world heights, so terrain edits do not move it.
pub fn parse_linked_dze(bytes: &[u8], w: &mut World, assets: &AssetIndex, classes: Option<&ClassIndex>, db: &ModelDb) -> Result<MappingImport> {
    let mut mapping = parse_dayz_objects(bytes, w, assets, classes, db)?;
    if !mapping.unresolved.is_empty() && classes.is_none() && db.root().is_dir() {
        let classes = ClassIndex::scan_work_drive(db.root());
        mapping = parse_dayz_objects(bytes, w, assets, Some(&classes), db)?;
    }
    anyhow::ensure!(mapping.unresolved.is_empty(), "Unresolved models: {}", mapping.unresolved.join(", "));
    for object in &mut mapping.objects {
        object.elevation = ObjectStore::origin_y(object, &w.height);
        object.flags |= FLAG_ABSOLUTE;
    }
    Ok(mapping)
}

/// Also checks flat-map bounds before mutating the model palette, including unresolved objects.
pub fn parse_flat_mapping(bytes: &[u8], w: &mut World, assets: &AssetIndex, classes: Option<&ClassIndex>, db: &ModelDb) -> Result<MappingImport> {
    import_placements(mapping_root(bytes)?, w, assets, classes, Some(w.meta.size_m()), db)
}

fn import_placements(
    mapping: Mapping, w: &mut World, assets: &AssetIndex, classes: Option<&ClassIndex>, side: Option<f32>, db: &ModelDb,
) -> Result<MappingImport> {
    let mut result = MappingImport { ignored_deletions: mapping.deletions, ..Default::default() };
    let mut unresolved: BTreeMap<String, usize> = BTreeMap::new();
    let mut resolved = Vec::new();
    for (index, item) in mapping.objects.into_iter().enumerate() {
        if item.editor_only {
            result.editor_only += 1;
            continue;
        }
        if item.broken {
            result.broken += 1;
            continue;
        }
        let i = index + 1;
        let name = item.name.as_str();
        let model = item.model.as_deref().map(str::trim).filter(|m| m.to_ascii_lowercase().ends_with(".p3d"));
        anyhow::ensure!(!name.trim().is_empty() || model.is_some(), "Mapping object {i} has no class or model");
        anyhow::ensure!(item.scale.is_finite() && item.scale > 0.0, "Invalid scale for mapping object {i} ({name})");
        let [x, _, z] = item.pos;
        if let Some(side) = side {
            anyhow::ensure!(x >= 0.0 && x < side && z >= 0.0 && z < side,
                "Object {i} ({name}) outside {side} m map: X={x}, Z={z}");
        }
        match model.and_then(|m| resolve_model(m, assets, classes)).or_else(|| resolve_model(name, assets, classes)) {
            Some(path) => {
                result.static_only += usize::from(item.has_runtime_data);
                resolved.push((item, path));
            }
            None => *unresolved.entry(name.to_string()).or_default() += 1,
        }
    }
    result.objects = resolved.into_iter().map(|(item, path)| {
        let model = w.objects.intern(&path);
        from_dayz_transform(item.pos, item.ypr, item.scale, model, w, db)
    }).collect();
    result.unresolved = unresolved.into_iter().map(|(name, n)| format!("{name} ({n})")).collect();
    Ok(result)
}

/// Serialises objects to DayZ Object Spawner JSON or DayZ Editor `.dze` JSON.
pub fn write_dayz_objects(
    w: &World,
    objects: &[&Obj],
    format: DayzObjectFormat,
    enable_ce_persistency: bool,
    classes: Option<&ClassIndex>,
    db: &ModelDb,
) -> Result<String> {
    match format {
        DayzObjectFormat::ObjectSpawnerJson => {
            let items: Vec<SpawnerItem> = objects
                .iter()
                .map(|o| {
                    let path = w.objects.model_path(o);
                    let (pos, ypr) = to_dayz_transform(o, w, db);
                    SpawnerItem {
                        name: export_name(path, format, classes),
                        pos,
                        ypr,
                        scale: o.scale,
                        enable_ce_persistency,
                    }
                })
                .collect();
            Ok(serde_json::to_string_pretty(&SpawnerFile { objects: items })?)
        }
        DayzObjectFormat::Dze => {
            let mut cam = [w.meta.size_m() * 0.5, 50.0, w.meta.size_m() * 0.5];
            let items: Vec<DzeObject> = objects
                .iter()
                .map(|o| {
                    let path = w.objects.model_path(o);
                    let (position, orientation) = to_dayz_transform(o, w, db);
                    let kind = export_name(path, format, classes);
                    DzeObject {
                        display_name: kind.clone(),
                        kind,
                        position,
                        orientation,
                        scale: o.scale,
                        flags: if enable_ce_persistency { 30 } else { 0 },
                    }
                })
                .collect();
            if let Some(first) = items.first() {
                cam = [first.position[0], first.position[1] + 20.0, first.position[2]];
            }
            let file = DzeFile {
                map_name: w.meta.map_id.clone(),
                camera_position: cam,
                editor_objects: items,
                editor_deleted_objects: Vec::new(),
            };
            Ok(serde_json::to_string_pretty(&file)?)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::WorldMeta;

    #[test]
    fn editor_binned_layout_and_truncation() {
        fn word(bytes: &mut Vec<u8>, value: u32) { bytes.extend(value.to_le_bytes()); }
        fn string(bytes: &mut Vec<u8>, value: &str) { word(bytes, value.len() as u32); bytes.extend(value.as_bytes()); }
        fn vector(bytes: &mut Vec<u8>, counted: bool, value: [f32; 3]) {
            if counted { word(bytes, 3); }
            for coordinate in value { word(bytes, coordinate.to_bits()); }
        }
        fn placement(bytes: &mut Vec<u8>, counted: bool, editor_only: bool, with_attachment: bool) {
            string(bytes, "ExampleClass");
            string(bytes, "Example object");
            vector(bytes, counted, [200.0, 75.0, 300.0]);
            vector(bytes, counted, [45.0, 10.0, -5.0]);
            word(bytes, 1.25f32.to_bits());
            word(bytes, 30); // editor display flags
            word(bytes, u32::from(with_attachment)); // parameters
            if with_attachment {
                string(bytes, "Label");
                string(bytes, "SerializableParam2<string, int>");
                string(bytes, "Note");
                word(bytes, 23);
            }
            for value in [editor_only, false, true, false] { word(bytes, u32::from(value)); }
            string(bytes, "dz/test.p3d");
            word(bytes, u32::from(with_attachment));
            if with_attachment {
                word(bytes, 27);
                placement(bytes, counted, false, false);
            }
        }

        for counted in [false, true] {
            let mut bytes = BIN_MAGIC.to_vec();
            word(&mut bytes, 8);
            string(&mut bytes, "Example");
            vector(&mut bytes, counted, [0.0; 3]);
            string(&mut bytes, "");
            for value in [0, 0, 0, 2] { word(&mut bytes, value); }
            placement(&mut bytes, counted, true, false);
            placement(&mut bytes, counted, false, true);
            word(&mut bytes, 1); // deletion in the original world
            string(&mut bytes, "Tree");
            vector(&mut bytes, counted, [40.0, 50.0, 60.0]);
            word(&mut bytes, 0);
            string(&mut bytes, "dz/tree.p3d");
            word(&mut bytes, 1); // camera track
            placement(&mut bytes, counted, false, false);
            word(&mut bytes, 2.0f32.to_bits());

            let mut world = World::new(WorldMeta::new("Flat", 64, 10.0), 50.0);
            let db = ModelDb::new("");
            let result = parse_flat_mapping(&bytes, &mut world, &AssetIndex::default(), None, &db).unwrap();
            assert!(result.unresolved.is_empty());
            assert_eq!((result.objects.len(), result.editor_only, result.ignored_deletions, result.static_only), (1, 1, 1, 1));
            assert_eq!(to_dayz_transform(&result.objects[0], &world, &db), ([200.0, 75.0, 300.0], [45.0, 10.0, -5.0]));
            assert_eq!(result.objects[0].scale, 1.25);
            assert!(mapping_root(&bytes[..bytes.len() - 1]).is_err());
            bytes[BIN_MAGIC.len()] = 9;
            assert!(mapping_root(&bytes).err().unwrap().to_string().contains("version 9"));
        }
    }

    #[test]
    fn json_dze_reports_hidden_and_editor_only_objects() {
        let data = br#"{"EditorObjects":[{"EditorOnly":true},{"Type":"dz/test.p3d","Position":"100 75 200","Orientation":"45 10 -5","Scale":1.25}],"EditorHiddenObjects":[{}]}"#;
        let mut world = World::new(WorldMeta::new("Flat", 64, 10.0), 50.0);
        let db = ModelDb::new("");
        let result = parse_flat_mapping(data, &mut world, &AssetIndex::default(), None, &db).unwrap();
        assert_eq!((result.objects.len(), result.editor_only, result.ignored_deletions), (1, 1, 1));
        assert_eq!(to_dayz_transform(&result.objects[0], &world, &db), ([100.0, 75.0, 200.0], [45.0, 10.0, -5.0]));
        assert!(parse_vec3(Some(&serde_json::json!("0 nope 1 2"))).is_none());
    }

    #[test]
    fn a_placement_with_a_nan_transform_is_skipped_and_the_rest_is_read() {
        fn word(bytes: &mut Vec<u8>, value: u32) { bytes.extend(value.to_le_bytes()); }
        fn string(bytes: &mut Vec<u8>, value: &str) { word(bytes, value.len() as u32); bytes.extend(value.as_bytes()); }
        fn vector(bytes: &mut Vec<u8>, value: [f32; 3]) {
            word(bytes, 3);
            for coordinate in value { word(bytes, coordinate.to_bits()); }
        }
        fn placement(bytes: &mut Vec<u8>, pos: [f32; 3], scale: f32) {
            string(bytes, "dz/test.p3d");
            string(bytes, "Test");
            vector(bytes, pos);
            vector(bytes, [0.0, 0.0, 0.0]);
            word(bytes, scale.to_bits());
            word(bytes, 0); // flags
            word(bytes, 0); // parameters
            for value in [false, false, false, false] { word(bytes, u32::from(value)); }
            string(bytes, "dz/test.p3d");
            word(bytes, 0); // attachment slots
        }

        let mut bytes = BIN_MAGIC.to_vec();
        word(&mut bytes, 8);
        string(&mut bytes, "Example");
        vector(&mut bytes, [0.0; 3]);
        string(&mut bytes, "");
        for value in [0, 0, 0, 3] { word(&mut bytes, value); } // credits, LastModified, CreationDate, placements
        placement(&mut bytes, [100.0, 50.0, 100.0], 1.0);
        // DayZ Editor can store a transform nobody ever moved as NaN; the bytes are 0xffc00000.
        placement(&mut bytes, [f32::from_bits(0xffc0_0000); 3], 1.0);
        placement(&mut bytes, [300.0, 50.0, 300.0], 1.0);
        word(&mut bytes, 0);
        word(&mut bytes, 0);

        let mut world = World::new(WorldMeta::new("Flat", 64, 10.0), 50.0);
        let db = ModelDb::new("");
        let result = parse_flat_mapping(&bytes, &mut world, &AssetIndex::default(), None, &db).unwrap();
        assert_eq!((result.objects.len(), result.broken), (2, 1));
        assert_eq!(to_dayz_transform(&result.objects[1], &world, &db), ([300.0, 50.0, 300.0], [0.0, 0.0, 0.0]));
        assert!(result.warnings().any(|w| w.contains("broken position")));
    }

    #[test]
    fn flat_mapping_preserves_coordinates_and_rejects_outside() {
        let mut w = World::new(WorldMeta::new("Flat", 64, 10.0), 50.0);
        let assets = AssetIndex::default();
        let data = br#"{"EditorObjects":[{"Type":"dz/test.p3d","Position":[100,75,200],"Orientation":[45,10,-5],"Scale":1.2}]}"#;
        let db = ModelDb::new("");
        db.put("dz\\test.p3d", crate::model_info::ModelInfo { center: [4.0, 6.0, -2.0], known: true, ..Default::default() });
        let imported = parse_flat_mapping(data, &mut w, &assets, None, &db).unwrap();
        assert!(imported.unresolved.is_empty());
        let object = imported.objects[0];
        assert_ne!(object.elevation, 25.0);
        assert_eq!(to_dayz_transform(&object, &w, &db), ([100.0,75.0,200.0],[45.0,10.0,-5.0]));
        imported.add_layer(&mut w, "DZE");
        let (wrp, missing) = crate::export::wrp_objects(&w, &db);
        assert!(missing.is_empty());
        assert_eq!(wrp[0].matrix[9..], [100.0, 75.0, 200.0]);
        let outside = br#"{"EditorObjects":[{"Type":"dz/test.p3d","Position":[640,75,200]}]}"#;
        assert!(parse_flat_mapping(outside, &mut w, &assets, None, &db).is_err());
    }

    #[test]
    fn round_trip_object_spawner_and_dze() {
        let mut w = World::new(WorldMeta::new("TestMap", 64, 8.0), 15.0);
        let mut classes = ClassIndex::default();
        classes.add_config(
            r#"
            class CfgVehicles {
                class HouseNoDestruct;
                class Land_Mil_GuardHouse : HouseNoDestruct {
                    scope = 2;
                    model = "\DZ\structures\military\houses\mil_guardhouse.p3d";
                };
            };
            "#,
        );
        classes.finish();
        let assets = AssetIndex::default();
        let db = ModelDb::new("");
        let m1 = w.objects.intern("dz\\structures\\military\\houses\\mil_guardhouse.p3d");
        let m2 = w.objects.intern("dz\\plants\\tree\\t_piceaAbies_2s.p3d");
        let o1 = Obj { x: 100.0, z: 200.0, elevation: 1.5, yaw: 45.0, pitch: 10.0, roll: -5.0, scale: 1.2, model: m1, flags: 0 };
        let o2 = Obj { x: 110.0, z: 210.0, elevation: 0.0, yaw: 180.0, pitch: 0.0, roll: 0.0, scale: 0.9, model: m2, flags: 0 };

        // Object Spawner JSON: building uses class name, plant uses P3D path.
        let json = write_dayz_objects(&w, &[&o1, &o2], DayzObjectFormat::ObjectSpawnerJson, true, Some(&classes), &db).unwrap();
        assert!(json.contains("\"Land_Mil_GuardHouse\""), "{json}");
        assert!(json.contains("DZ\\\\plants\\\\tree\\\\t_piceaabies_2s.p3d"), "{json}");
        assert!(json.contains("\"enableCEPersistency\": true"), "{json}");

        let imported = parse_dayz_objects(json.as_bytes(), &mut w, &assets, Some(&classes), &db).unwrap();
        assert!(imported.unresolved.is_empty(), "{:?}", imported.unresolved);
        let back = imported.objects;
        assert_eq!(back.len(), 2);
        assert!((back[0].x - 100.0).abs() < 1e-4 && (back[0].z - 200.0).abs() < 1e-4);
        assert!((back[0].elevation - 1.5).abs() < 1e-4);
        assert!((back[0].yaw - 45.0).abs() < 1e-4 && (back[0].pitch - 10.0).abs() < 1e-4 && (back[0].roll - (-5.0)).abs() < 1e-4);
        assert!((back[0].scale - 1.2).abs() < 1e-4);

        // DayZ Editor .dze round-trip.
        let dze = write_dayz_objects(&w, &[&o1], DayzObjectFormat::Dze, false, Some(&classes), &db).unwrap();
        assert!(dze.contains("\"EditorObjects\"") && dze.contains("\"MapName\": \"TestMap\""), "{dze}");
        let imported = parse_dayz_objects(dze.as_bytes(), &mut w, &assets, Some(&classes), &db).unwrap();
        assert!(imported.unresolved.is_empty(), "{:?}", imported.unresolved);
        let back_dze = imported.objects;
        assert_eq!(back_dze.len(), 1);
        assert!((back_dze[0].elevation - 1.5).abs() < 1e-4);
        assert!((back_dze[0].pitch - 10.0).abs() < 1e-4 && (back_dze[0].roll - (-5.0)).abs() < 1e-4);
    }

    #[test]
    fn linked_dze_refresh_replaces_only_its_layer_and_keeps_unchanged_ids() -> Result<()> {
        let mut world = World::new(WorldMeta::new("Linked", 64, 8.0), 50.0);
        let layer = world.add_object_layer("Mapping");
        world.object_layers[layer as usize].linked_dze = Some("mapping.dze".into());
        let db = ModelDb::new("");
        let assets = AssetIndex::default();
        let mut source = world.lite();
        let file = |positions: &[[f32; 3]]| serde_json::to_vec(&serde_json::json!({
            "EditorObjects": positions.iter().map(|pos| serde_json::json!({
                "Type": "mod/test.p3d",
                "Position": pos,
                "Orientation": [0, 0, 0],
                "Scale": 1,
            })).collect::<Vec<_>>(),
        })).unwrap();
        let first = [[90.0, 60.0, 100.0], [100.0, 61.0, 100.0]];
        let map = parse_linked_dze(&file(&first), &mut source, &assets, None, &db)?;
        let initial = sync_linked_layer(&mut world, layer, &source.objects.models, map.objects);
        let unchanged = initial[0].0;
        let stable_uid = world.objects.uid(unchanged);
        let mut manual = *world.objects.get(unchanged).unwrap();
        manual.set_layer(0);
        let manual_id = world.objects.insert(manual);
        assert_eq!(ObjectStore::origin_y(&manual, &world.height), 60.0);
        assert!(!world.object_interactive(world.objects.get(unchanged).unwrap()));

        let map = parse_linked_dze(&file(&[first[1], first[0]]), &mut source, &assets, None, &db)?;
        assert!(sync_linked_layer(&mut world, layer, &source.objects.models, map.objects).is_empty());
        let current = [[110.0, 65.0, 100.0], first[0]];
        let map = parse_linked_dze(&file(&current), &mut source, &assets, None, &db)?;
        let changes = sync_linked_layer(&mut world, layer, &source.objects.models, map.objects);
        assert_eq!(changes.len(), 1);
        assert_eq!(world.objects.uid(unchanged), stable_uid);
        assert_eq!(world.objects.get(manual_id), Some(&manual));
        assert!(parse_linked_dze(b"{", &mut source, &assets, None, &db).is_err());
        let output = tempfile::tempdir()?;
        let report = crate::export::run(
            &world,
            &db,
            &crate::export::ExportOptions {
                root: output.path().to_path_buf(),
                layers: true,
                world: true,
                config: true,
                source: false,
            },
            &crate::Job::default(),
        )?;
        let bytes = std::fs::read(report.folder.join("world/linked.wrp"))?;
        let wrp = crate::wrp::Wrp::parse(&bytes)?;
        assert_eq!(wrp.objects.len(), 3);
        assert!(wrp.objects.iter().any(|object|
            object.model.ends_with("test.p3d") && object.matrix[9..12] == current[0]
        ));
        assert!(!wrp.objects.iter().any(|object| object.matrix[9..12] == first[1]));

        let mut history = crate::edit::History::default();
        history.push("Update link", crate::edit::Change::Objects(changes));
        history.undo(&mut world);
        assert_eq!(world.objects.get(initial[1].0).unwrap().x, first[1][0]);

        let map = parse_linked_dze(&file(&[]), &mut source, &assets, None, &db)?;
        assert_eq!(sync_linked_layer(&mut world, layer, &source.objects.models, map.objects).len(), 2);
        assert_eq!(world.objects.len(), 1);
        let project = tempfile::tempdir()?;
        crate::project::save(&world, project.path(), crate::project::SaveParts::ALL)?;
        let reopened = crate::project::load(project.path())?;
        assert_eq!(reopened.object_layers[layer as usize].linked_dze.as_deref(), Some(std::path::Path::new("mapping.dze")));
        assert_eq!(reopened.objects.len(), 1);
        Ok(())
    }
}
