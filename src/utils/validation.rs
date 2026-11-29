use crate::api::models::{MenuOptionGroup, SelectedOptionGroup};
use crate::errors::{Result, WoltError};
use std::collections::{HashMap, HashSet};

/// Wolt real venue IDs are 24-character hex Mongo ObjectIDs (slugs cause "phantom baskets").
pub fn is_venue_object_id(id: &str) -> bool {
    id.len() == 24 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub fn validate_non_empty_id(label: &str, value: &str) -> Result<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(WoltError::Validation(format!("{label} cannot be empty")));
    }
    if trimmed.len() > 256 || trimmed.chars().any(|c| c.is_control()) {
        return Err(WoltError::Validation(format!(
            "{label} contains invalid characters or length"
        )));
    }
    Ok(trimmed.to_string())
}

pub fn validate_coordinates(lat: f64, lon: f64) -> Result<()> {
    if !lat.is_finite() || !(-90.0..=90.0).contains(&lat) {
        return Err(WoltError::Location(format!("Invalid latitude {lat}")));
    }
    if !lon.is_finite() || !(-180.0..=180.0).contains(&lon) {
        return Err(WoltError::Location(format!("Invalid longitude {lon}")));
    }
    Ok(())
}

pub fn validate_quantity(qty: u32, max_qty: Option<u32>) -> Result<u32> {
    if qty == 0 {
        return Err(WoltError::Validation(
            "Quantity must be at least 1 (use `cart remove` to delete an item)".into(),
        ));
    }
    let limit = max_qty.filter(|&m| m > 0).unwrap_or(99);
    if qty > limit {
        return Err(WoltError::Validation(format!(
            "Quantity {qty} exceeds maximum allowed ({limit})"
        )));
    }
    Ok(qty)
}

/// Validate Wolt option group rules (`required`, `min`, `max`, `max_single_selections`,
/// and `prerequisite_values` gating conditional option groups).
pub fn validate_option_selections(
    groups: &[MenuOptionGroup],
    selected: &[SelectedOptionGroup],
) -> Result<()> {
    let mut selected_by_group: HashMap<&str, &SelectedOptionGroup> = HashMap::new();
    let mut selected_value_ids: HashSet<&str> = HashSet::new();

    for sg in selected {
        selected_by_group.insert(sg.group_id.as_str(), sg);
        for v in &sg.values {
            if v.count > 0 {
                selected_value_ids.insert(v.id.as_str());
            }
        }
    }

    let known_groups: HashSet<&str> = groups.iter().map(|g| g.group_id.as_str()).collect();
    for sg in selected {
        if !known_groups.contains(sg.group_id.as_str()) {
            return Err(WoltError::InvalidCustomization(format!(
                "Unknown option group `{}`",
                sg.group_id
            )));
        }
    }

    for group in groups {
        // Conditional groups only activate when all prerequisite value IDs are selected.
        let prerequisites_met = if group.prerequisites.is_empty() {
            true
        } else {
            group
                .prerequisites
                .iter()
                .all(|p| selected_value_ids.contains(p.value_id.as_str()))
        };

        let sel_vals = selected_by_group
            .get(group.group_id.as_str())
            .map(|s| s.values.as_slice())
            .unwrap_or(&[]);

        if !prerequisites_met {
            if !sel_vals.is_empty() {
                return Err(WoltError::InvalidCustomization(format!(
                    "Option group `{}` is conditional on an unselected prerequisite option",
                    group.name
                )));
            }
            continue;
        }

        let valid_value_ids: HashSet<&str> = group.values.iter().map(|v| v.id.as_str()).collect();
        let mut total_count: u32 = 0;
        for v in sel_vals {
            if !valid_value_ids.contains(v.id.as_str()) {
                return Err(WoltError::InvalidCustomization(format!(
                    "Option value `{}` does not belong to group `{}`",
                    v.id, group.name
                )));
            }
            if let Some(single_max) = group.max_single_selections {
                if single_max > 0 && v.count > single_max {
                    return Err(WoltError::InvalidCustomization(format!(
                        "Option `{}` in `{}` exceeds single-selection max {}",
                        v.id, group.name, single_max
                    )));
                }
            }
            total_count = total_count.saturating_add(v.count);
        }

        let eff_min = if group.required && group.min == 0 {
            1
        } else {
            group.min
        };
        if total_count < eff_min {
            return Err(WoltError::InvalidCustomization(format!(
                "Option group `{}` requires at least {} selection(s), got {}",
                group.name, eff_min, total_count
            )));
        }
        if let Some(max) = group.max {
            if max > 0 && total_count > max {
                return Err(WoltError::InvalidCustomization(format!(
                    "Option group `{}` allows at most {} selection(s), got {}",
                    group.name, max, total_count
                )));
            }
        }
    }

    Ok(())
}
