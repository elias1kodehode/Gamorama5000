use std::mem::{align_of, size_of};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Position(pub [f32; 2]);
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Velocity(pub [f32; 2]);
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Force(pub [f32; 2]);
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct InverseMass(pub f32);
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lifetime(pub u32);
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Health(pub u32);
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Radius(pub f32);
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sprite {
    pub image: u16,
    pub layer: i16,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Gameplay {
    pub faction: u16,
    pub score: u16,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Marker;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LargePayload(pub [u64; 16]);

// Generate the closed test schema from one list. Storage implementations
// choose their own layout. Components is a bundle for setup and inspection.
macro_rules! schema {
    ($( $field:ident : $ty:ident ),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Kind { $($ty),+ }

        impl Kind {
            pub const ALL: [Self; 11] = [$(Self::$ty),+];

            pub fn layout(self) -> (&'static str, usize, usize) {
                match self { $(Self::$ty => (stringify!($ty), size_of::<$ty>(), align_of::<$ty>())),+ }
            }
        }

        #[derive(Clone, Copy, Debug, PartialEq)]
        pub enum Component { $($ty($ty)),+ }

        impl Component {
            pub fn kind(self) -> Kind {
                match self { $(Self::$ty(_) => Kind::$ty),+ }
            }
        }

        #[derive(Clone, Copy, Debug, Default, PartialEq)]
        pub struct Components { $(pub $field: Option<$ty>),+ }

        impl Components {
            pub fn get(&self, kind: Kind) -> Option<Component> {
                match kind { $(Kind::$ty => self.$field.map(Component::$ty)),+ }
            }

            pub fn contains(&self, kind: Kind) -> bool {
                match kind { $(Kind::$ty => self.$field.is_some()),+ }
            }

            pub fn insert(&mut self, value: Component) -> Option<Component> {
                match value { $(Component::$ty(value) => self.$field.replace(value).map(Component::$ty)),+ }
            }

            pub fn remove(&mut self, kind: Kind) -> Option<Component> {
                match kind { $(Kind::$ty => self.$field.take().map(Component::$ty)),+ }
            }

            pub fn payload_bytes(&self) -> usize {
                0 $(+ usize::from(self.$field.is_some()) * size_of::<$ty>())+
            }
        }
    };
}

schema! {
    position: Position,
    velocity: Velocity,
    force: Force,
    inverse_mass: InverseMass,
    lifetime: Lifetime,
    health: Health,
    radius: Radius,
    sprite: Sprite,
    gameplay: Gameplay,
    marker: Marker,
    large: LargePayload,
}
