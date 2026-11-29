use super::bit;
use crate::{
    Component, Components, EditError, Force, Gameplay, Health, InverseMass, Kind, LargePayload,
    Lifetime, Marker, Memory, Position, Radius, Sprite, Velocity,
};

macro_rules! columns {
    ($($column:ident : $bundle:ident => $ty:ident),+ $(,)?) => {
        /// Each enabled vector stores one typed value per entity row.
        /// Disabled columns correspond to kinds outside the table signature.
        pub(super) struct Columns {
            $(pub(super) $column: Option<Vec<$ty>>),+
        }

        impl Columns {
            pub(super) fn new(signature: u16) -> Self {
                Self {
                    $($column: (signature & bit(Kind::$ty) != 0).then(Vec::new)),+
                }
            }

            pub(super) fn bundle_signature(row: &Components) -> u16 {
                0 $(| if row.$bundle.is_some() { bit(Kind::$ty) } else { 0 })+
            }

            pub(super) fn push_bundle(&mut self, row: &Components) {
                $(
                    if let Some(column) = &mut self.$column {
                        column.push(row.$bundle.expect("bundle matches table signature"));
                    } else {
                        debug_assert!(row.$bundle.is_none(), "bundle matches table signature");
                    }
                )+
            }

            pub(super) fn remove_row(&mut self, row: usize) {
                $(
                    if let Some(column) = &mut self.$column {
                        column.swap_remove(row);
                    }
                )+
            }

            /// Moves a row between tables whose signatures differ by one kind.
            /// On insertion the caller completes the new row with push_component.
            /// On removal the excluded column's value is returned.
            pub(super) fn transfer_row(&mut self, row: usize, target: &mut Self) -> Option<Component> {
                let mut removed = None;
                $(
                    if let Some(source) = &mut self.$column {
                        let value = source.swap_remove(row);
                        if let Some(destination) = &mut target.$column {
                            destination.push(value);
                        } else {
                            debug_assert!(removed.is_none(), "migration removes at most one kind");
                            removed = Some(Component::$ty(value));
                        }
                    }
                )+
                removed
            }

            pub(super) fn push_component(&mut self, value: Component) {
                match value {
                    $(Component::$ty(value) => self.$column
                        .as_mut()
                        .expect("destination has the new component column")
                        .push(value)),+
                }
            }

            pub(super) fn get(&self, row: usize, kind: Kind) -> Option<Component> {
                match kind {
                    $(Kind::$ty => self.$column.as_ref()?.get(row).copied().map(Component::$ty)),+
                }
            }

            pub(super) fn replace(&mut self, row: usize, value: Component) -> Component {
                match value {
                    $(Component::$ty(value) => {
                        let column = self.$column.as_mut().expect("table has the component column");
                        Component::$ty(std::mem::replace(&mut column[row], value))
                    }),+
                }
            }

            pub(super) fn modify(
                &mut self,
                row: usize,
                kind: Kind,
                edit: impl FnOnce(Component) -> Component,
            ) -> Result<bool, EditError> {
                match kind {
                    $(Kind::$ty => {
                        let Some(value) = self.$column.as_mut().and_then(|column| column.get_mut(row)) else {
                            return Ok(false);
                        };
                        let Component::$ty(replacement) = edit(Component::$ty(*value)) else {
                            return Err(EditError::ChangedKind);
                        };
                        *value = replacement;
                        Ok(true)
                    }),+
                }
            }

            pub(super) fn add_memory(&self, memory: &mut Memory) {
                $(
                    if let Some(column) = &self.$column {
                        let capacity_bytes = column.capacity() * size_of::<$ty>();
                        let payload_bytes = column.len() * size_of::<$ty>();
                        memory.component_capacity += capacity_bytes;
                        memory.live_payload += payload_bytes;
                        if let Some(unused) = &mut memory.reserved_unused {
                            *unused += capacity_bytes - payload_bytes;
                        }
                    }
                )+
            }
        }
    };
}

columns! {
    positions: position => Position,
    velocities: velocity => Velocity,
    forces: force => Force,
    inverse_masses: inverse_mass => InverseMass,
    lifetimes: lifetime => Lifetime,
    health: health => Health,
    radii: radius => Radius,
    sprites: sprite => Sprite,
    gameplay: gameplay => Gameplay,
    markers: marker => Marker,
    large: large => LargePayload,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moving_row(offset: f32) -> Components {
        Components {
            position: Some(Position([offset, offset * 2.0])),
            velocity: Some(Velocity([-offset, offset])),
            ..Components::default()
        }
    }

    #[test]
    fn transfer_keeps_shared_values_and_compacts_the_source() {
        let [a, b, c] = [moving_row(1.0), moving_row(2.0), moving_row(3.0)];
        let marked = Components {
            marker: Some(Marker),
            ..moving_row(4.0)
        };
        let mut moving = Columns::new(Columns::bundle_signature(&a));
        let mut expanded = Columns::new(Columns::bundle_signature(&marked));
        for row in [a, b, c] {
            moving.push_bundle(&row);
        }
        expanded.push_bundle(&marked);

        assert_eq!(moving.transfer_row(1, &mut expanded), None);
        expanded.push_component(Component::Marker(Marker));
        for kind in [Kind::Position, Kind::Velocity] {
            assert_eq!(moving.get(0, kind), a.get(kind));
            assert_eq!(moving.get(1, kind), c.get(kind));
            assert_eq!(expanded.get(1, kind), b.get(kind));
        }
        assert_eq!(
            expanded.get(1, Kind::Marker),
            Some(Component::Marker(Marker))
        );

        assert_eq!(
            expanded.transfer_row(1, &mut moving),
            Some(Component::Marker(Marker))
        );
        assert_eq!(expanded.get(0, Kind::Position), marked.get(Kind::Position));
        assert_eq!(expanded.get(1, Kind::Position), None);
        assert_eq!(moving.get(2, Kind::Position), b.get(Kind::Position));
        assert_eq!(moving.get(2, Kind::Marker), None);

        moving.remove_row(0);
        assert_eq!(moving.get(0, Kind::Position), b.get(Kind::Position));
        assert_eq!(moving.get(0, Kind::Velocity), b.get(Kind::Velocity));
        assert_eq!(moving.get(2, Kind::Velocity), None);
    }

    #[test]
    fn edits_preserve_column_kinds_and_return_previous_values() {
        let original = moving_row(1.0);
        let replacement = Position([7.0, 8.0]);
        let mut columns = Columns::new(Columns::bundle_signature(&original));
        columns.push_bundle(&original);
        assert_eq!(
            columns.replace(0, Component::Position(replacement)),
            Component::Position(original.position.unwrap())
        );
        assert_eq!(
            columns.modify(0, Kind::Position, |_| Component::Marker(Marker)),
            Err(EditError::ChangedKind)
        );
        assert_eq!(
            columns.get(0, Kind::Position),
            Some(Component::Position(replacement))
        );
        assert_eq!(columns.modify(0, Kind::Position, |value| value), Ok(true));
        assert_eq!(
            columns.modify(0, Kind::Marker, |_| panic!(
                "absent component is never edited"
            )),
            Ok(false)
        );
    }

    #[test]
    fn counts_allocated_payload_and_marker_uses_no_component_bytes() {
        let row = Components {
            marker: Some(Marker),
            large: Some(LargePayload([7; 16])),
            ..Components::default()
        };
        let mut columns = Columns::new(Columns::bundle_signature(&row));
        columns.push_bundle(&row);
        let capacity = columns.large.as_ref().unwrap().capacity() * size_of::<LargePayload>();
        let mut memory = Memory {
            reserved_unused: Some(0),
            ..Memory::default()
        };
        columns.add_memory(&mut memory);
        assert_eq!(memory.component_capacity, capacity);
        assert_eq!(memory.live_payload, size_of::<LargePayload>());
        assert_eq!(memory.reserved_unused, Some(capacity - memory.live_payload));

        columns.remove_row(0);
        let mut memory = Memory {
            reserved_unused: Some(0),
            ..Memory::default()
        };
        columns.add_memory(&mut memory);
        assert_eq!(memory.component_capacity, capacity);
        assert_eq!(memory.live_payload, 0);
        assert_eq!(memory.reserved_unused, Some(capacity));
    }
}
