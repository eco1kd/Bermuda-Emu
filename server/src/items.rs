//! Static item catalog (all Free Fire items up to and including patch OB37).
//!
//! Source: `ItemData_2022_OB37.json` in the repository root. Every object has an
//! `"itemID"` field (a decimal string). All IDs are parsed at first use and
//! cached for the whole lifetime of the process.

use serde_json::Value;
use std::collections::HashSet;
use std::sync::LazyLock;

const ITEM_DATA_JSON: &str = include_str!("../../ItemData_2022_OB37.json");

/// Keep only wearable/cosmetic items whose assets exist in OBB 1.94.1 or the
/// live 1.70.926 CDN (`optionalab_1..278`, covering OB01–OB31/early OB32).
/// Drops post-1.70 OB33–OB37 items (`mid >= 33` / `>= 32`, which 404 as 0.00M/0.00M)
/// and non-wearable crates/vouchers/badges (`170`, `400`, `700..899`, `1001+`, `2000`).
fn is_available_wearable(id: u32) -> bool {
    let pfx = id / 1_000_000;
    let mid = (id / 1_000) % 1_000;
    match pfx {
        // Characters (female / male)
        101 | 102 => true,
        // Clothes: Tops (203), Bottoms (204), Shoes (205), Head/Hair/Mask (211), Facepaint (214)
        // Buckets 0..=1 are pre-OB33 (matching the 279 live optionalab_* bundles); 33..=37 are OB33–OB37 (missing on CDN).
        203 | 204 | 205 | 211 | 214 => mid <= 1,
        // Collection & Armory: Default bag (900), Banners (901), Avatars (902), LootBox (903),
        // Backpacks (904), Parachutes (905), Skyboards (906), Weapon skins (907), Vehicles (908),
        // Emotes (909), Pins (910), Skywings (911), Group anims (912), Music (913)
        900..=913 => mid <= 31,
        // Pets, pet actions, pet skins, pet skills
        1300 | 1309 | 1310 | 1315 => mid <= 31,
        _ => false,
    }
}

/// Filtered wearable item IDs available in OBB 1.94.1 + live CDN (no dead OB33–OB37 cloud icons).
static ALL_ITEM_IDS: LazyLock<Vec<u32>> = LazyLock::new(|| {
    let parsed: Vec<Value> = match serde_json::from_str(ITEM_DATA_JSON) {
        Ok(v) => v,
        Err(e) => {
            tracing::error!("ItemData_2022_OB37.json parse error: {}", e);
            return Vec::new();
        }
    };

    let mut seen: HashSet<u32> = HashSet::with_capacity(parsed.len());
    let mut ids: Vec<u32> = Vec::with_capacity(8192);
    let mut filtered_out = 0usize;
    for entry in &parsed {
        let id = match entry.get("itemID") {
            Some(Value::String(s)) => s.trim().parse::<u32>().ok(),
            Some(Value::Number(n)) => n.as_u64().and_then(|n| u32::try_from(n).ok()),
            _ => None,
        };
        if let Some(id) = id {
            if is_available_wearable(id) {
                if seen.insert(id) {
                    ids.push(id);
                }
            } else {
                filtered_out += 1;
            }
        }
    }
    tracing::info!(
        "item catalog loaded: {} wearable/available ids ({} total entries, {} filtered out as post-1.70/non-wearable)",
        ids.len(),
        parsed.len(),
        filtered_out
    );
    ids
});

static ALL_ITEM_SET: LazyLock<HashSet<u32>> =
    LazyLock::new(|| ALL_ITEM_IDS.iter().copied().collect());

/// Wearable item IDs available in OBB 1.94.1 + CDN cache.
pub fn all_item_ids() -> &'static [u32] {
    ALL_ITEM_IDS.as_slice()
}

/// `true` if `id` is a valid available catalog item (can be owned / equipped).
pub fn is_valid_item(id: u32) -> bool {
    ALL_ITEM_SET.contains(&id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_has_filtered_wearables() {
        let ids = all_item_ids();
        assert!(ids.len() > 6_000 && ids.len() < 9_000, "unexpected count: {}", ids.len());
        // Classic OB01–OB31 items are present
        assert!(is_valid_item(203000001));
        assert!(is_valid_item(211000001));
        assert!(is_valid_item(901000001));
        assert!(is_valid_item(907000001));
        // Post-1.70 OB37 items & event badge tokens are filtered out
        assert!(!is_valid_item(203037001));
        assert!(!is_valid_item(1001000001));
        assert!(!is_valid_item(1));
    }
}
