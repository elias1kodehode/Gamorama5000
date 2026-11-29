use super::{ComponentKey, SceneEntityId, SceneError, SceneLimit};

/// An authored component record. The checked document boundary rejects
/// a zero schema version. Payload meaning belongs to the application.
#[derive(Debug)]
pub struct ComponentRecord<P> {
    pub key: ComponentKey,
    pub version: u32,
    pub payload: P,
}

/// An authored entity input record. A document checks its component list.
#[derive(Debug)]
pub struct SceneEntity<P> {
    pub id: SceneEntityId,
    pub components: Vec<ComponentRecord<P>>,
}

/// Per-document collection limits, checked when constructing or editing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SceneLimits {
    pub entities: usize,
    pub components_per_entity: usize,
    pub total_components: usize,
}

impl Default for SceneLimits {
    fn default() -> Self {
        Self {
            entities: 16_384,
            components_per_entity: 64,
            total_components: 131_072,
        }
    }
}

/// A structurally valid, editable version-1 authored scene.
///
/// Entities and their component records stay sorted by ID and key. The
/// document owns its records and exposes them through shared references.
/// Only payloads can be borrowed mutably. Payload semantics and references
/// are outside structural validation.
///
/// Failed edits leave logical contents and ID issuance unchanged. An
/// unsuccessful add drops the rejected record. Fallible vector reservations
/// report their error. Payload destructors may panic.
#[derive(Debug)]
pub struct SceneDocument<P> {
    last_entity_id: u32,
    entities: Vec<SceneEntity<P>>,
    total_components: usize,
    limits: SceneLimits,
}

impl<P> Default for SceneDocument<P> {
    fn default() -> Self {
        Self::new()
    }
}

impl<P> SceneDocument<P> {
    pub const FORMAT_VERSION: u32 = 1;

    /// Start an empty document with default limits and no issued IDs.
    pub fn new() -> Self {
        Self::with_limits(SceneLimits::default())
    }

    /// Start an empty document with limits fixed for its editing lifetime.
    pub fn with_limits(limits: SceneLimits) -> Self {
        Self {
            last_entity_id: 0,
            entities: Vec::new(),
            total_components: 0,
            limits,
        }
    }

    /// Validate and take ownership of input records, sorting them in place.
    ///
    /// A failed construction drops all input records. The supplied high-water
    /// mark is retained even if the document is empty or IDs have gaps.
    pub fn from_records(
        format_version: u32,
        last_entity_id: u32,
        mut entities: Vec<SceneEntity<P>>,
        limits: SceneLimits,
    ) -> Result<Self, SceneError> {
        if format_version != Self::FORMAT_VERSION {
            return Err(SceneError::UnsupportedFormatVersion(format_version));
        }
        check_limit(entities.len(), limits.entities, SceneLimit::Entities, None)?;
        let mut total_components = 0;
        for entity in &entities {
            check_limit(
                entity.components.len(),
                limits.components_per_entity,
                SceneLimit::ComponentsPerEntity,
                Some(entity.id),
            )?;
            total_components = check_total(total_components, entity.components.len(), limits)?;
        }

        entities.sort_unstable_by_key(|entity| entity.id);
        if let Some(last) = entities.last()
            && last.id.get() > last_entity_id
        {
            return Err(SceneError::InvalidHighWaterMark {
                last_entity_id,
                greatest: last.id,
            });
        }
        for pair in entities.windows(2) {
            if pair[0].id == pair[1].id {
                return Err(SceneError::DuplicateEntity(pair[0].id));
            }
        }
        for entity in &mut entities {
            validate_components(entity)?;
        }
        Ok(Self {
            last_entity_id,
            entities,
            total_components,
            limits,
        })
    }

    pub fn format_version(&self) -> u32 {
        Self::FORMAT_VERSION
    }

    /// The greatest number issued in the retained document lineage.
    pub fn last_entity_id(&self) -> u32 {
        self.last_entity_id
    }

    pub fn entities(&self) -> &[SceneEntity<P>] {
        &self.entities
    }

    pub fn total_components(&self) -> usize {
        self.total_components
    }

    pub fn limits(&self) -> SceneLimits {
        self.limits
    }

    /// Find an authored entity. An absent ID returns `None`.
    pub fn entity(&self, id: SceneEntityId) -> Option<&SceneEntity<P>> {
        self.entity_index(id)
            .ok()
            .map(|index| &self.entities[index])
    }

    /// Append an empty entity and commit its new ID after reserving storage.
    pub fn create_entity(&mut self) -> Result<SceneEntityId, SceneError> {
        self.create_entity_with_reserve(1)
    }

    fn create_entity_with_reserve(
        &mut self,
        additional: usize,
    ) -> Result<SceneEntityId, SceneError> {
        let next = self
            .last_entity_id
            .checked_add(1)
            .ok_or(SceneError::EntityIdExhausted)?;
        let id = SceneEntityId::new(next).expect("incremented ID is nonzero");
        if self.entities.len() >= self.limits.entities {
            return Err(SceneError::LimitExceeded {
                limit: SceneLimit::Entities,
                maximum: self.limits.entities,
                entity: None,
            });
        }
        self.entities
            .try_reserve(additional.max(1))
            .map_err(SceneError::ReservationFailed)?;
        self.entities.push(SceneEntity {
            id,
            components: Vec::new(),
        });
        self.last_entity_id = next;
        Ok(id)
    }

    /// Remove and return an entity and all owned records. An absent ID
    /// returns `None`. The last-issued ID remains unchanged.
    pub fn remove_entity(&mut self, id: SceneEntityId) -> Option<SceneEntity<P>> {
        let index = self.entity_index(id).ok()?;
        let entity = self.entities.remove(index);
        self.total_components -= entity.components.len();
        Some(entity)
    }

    /// Add a new record. A missing entity or duplicate key is an error.
    /// On error the supplied record is consumed.
    pub fn add_component(
        &mut self,
        id: SceneEntityId,
        record: ComponentRecord<P>,
    ) -> Result<(), SceneError> {
        self.add_component_with_reserve(id, record, 1)
    }

    fn add_component_with_reserve(
        &mut self,
        id: SceneEntityId,
        record: ComponentRecord<P>,
        additional: usize,
    ) -> Result<(), SceneError> {
        let index = self.entity_index(id)?;
        if record.version == 0 {
            return Err(SceneError::InvalidComponentVersion {
                entity: id,
                key: record.key,
            });
        }
        let components = &mut self.entities[index].components;
        let index = match component_index(components, &record.key) {
            Ok(_) => {
                return Err(SceneError::DuplicateComponent {
                    entity: id,
                    key: record.key,
                });
            }
            Err(index) => index,
        };
        if components.len() >= self.limits.components_per_entity {
            return Err(SceneError::LimitExceeded {
                limit: SceneLimit::ComponentsPerEntity,
                maximum: self.limits.components_per_entity,
                entity: Some(id),
            });
        }
        let total = check_total(self.total_components, 1, self.limits)?;
        components
            .try_reserve(additional.max(1))
            .map_err(SceneError::ReservationFailed)?;
        components.insert(index, record);
        self.total_components = total;
        Ok(())
    }

    /// Remove and return an owned record. A missing entity is an error.
    /// A missing component on a present entity returns `Ok(None)`.
    pub fn remove_component(
        &mut self,
        id: SceneEntityId,
        key: &ComponentKey,
    ) -> Result<Option<ComponentRecord<P>>, SceneError> {
        let index = self.entity_index(id)?;
        let components = &mut self.entities[index].components;
        let Ok(index) = component_index(components, key) else {
            return Ok(None);
        };
        let record = components.remove(index);
        self.total_components -= 1;
        Ok(Some(record))
    }

    /// Find a record. A missing entity is an error and a missing component
    /// returns `Ok(None)`.
    pub fn component(
        &self,
        id: SceneEntityId,
        key: &ComponentKey,
    ) -> Result<Option<&ComponentRecord<P>>, SceneError> {
        let components = &self.entities[self.entity_index(id)?].components;
        Ok(component_index(components, key)
            .ok()
            .map(|index| &components[index]))
    }

    /// Borrow a payload mutably without changing its key or schema version.
    /// Missing entities and components behave as in [Self::component].
    pub fn payload_mut(
        &mut self,
        id: SceneEntityId,
        key: &ComponentKey,
    ) -> Result<Option<&mut P>, SceneError> {
        let index = self.entity_index(id)?;
        let components = &mut self.entities[index].components;
        Ok(component_index(components, key)
            .ok()
            .map(|index| &mut components[index].payload))
    }

    fn entity_index(&self, id: SceneEntityId) -> Result<usize, SceneError> {
        self.entities
            .binary_search_by_key(&id, |entity| entity.id)
            .map_err(|_| SceneError::MissingEntity(id))
    }
}

fn component_index<P>(
    components: &[ComponentRecord<P>],
    key: &ComponentKey,
) -> Result<usize, usize> {
    components.binary_search_by(|record| record.key.cmp(key))
}

fn validate_components<P>(entity: &mut SceneEntity<P>) -> Result<(), SceneError> {
    let components = &mut entity.components;
    components.sort_unstable_by(|a, b| a.key.cmp(&b.key));
    if let Some(index) = components.iter().position(|record| record.version == 0) {
        return Err(SceneError::InvalidComponentVersion {
            entity: entity.id,
            key: components.swap_remove(index).key,
        });
    }
    if let Some(index) = components
        .windows(2)
        .position(|pair| pair[0].key == pair[1].key)
    {
        return Err(SceneError::DuplicateComponent {
            entity: entity.id,
            key: components.swap_remove(index).key,
        });
    }
    Ok(())
}

fn check_limit(
    count: usize,
    maximum: usize,
    limit: SceneLimit,
    entity: Option<SceneEntityId>,
) -> Result<(), SceneError> {
    if count > maximum {
        return Err(SceneError::LimitExceeded {
            limit,
            maximum,
            entity,
        });
    }
    Ok(())
}

fn check_total(count: usize, additional: usize, limits: SceneLimits) -> Result<usize, SceneError> {
    let total = count
        .checked_add(additional)
        .ok_or(SceneError::ComponentCountOverflow)?;
    check_limit(
        total,
        limits.total_components,
        SceneLimit::TotalComponents,
        None,
    )?;
    Ok(total)
}

#[cfg(test)]
mod tests;
