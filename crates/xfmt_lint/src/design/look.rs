//! Which part of an element's look a CSS property decides.

/// Something that a design system decides for its components. Where they are and how much room
/// they take is up to the page around them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Look {
    Color,
    Type,
    Spacing,
    Shape,
    Effects,
    Motion,
}

impl Look {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Color => "color",
            Self::Type => "type",
            Self::Spacing => "inner spacing",
            Self::Shape => "shape",
            Self::Effects => "effects",
            Self::Motion => "motion",
        }
    }

    /// Finds what some properties that are set together change, or `None` if it is only layout.
    pub(super) fn of<'a>(properties: impl Iterator<Item = &'a str> + Clone) -> Option<Self> {
        let hides = |property| property == "position";
        if properties.clone().any(hides) {
            return None;
        }
        properties.filter_map(Self::of_property).next()
    }

    pub(super) fn of_property(property: &str) -> Option<Self> {
        let name = property.strip_prefix("--tw-").unwrap_or(property);
        let name = name.strip_prefix("-webkit-").unwrap_or(name);
        let starts = |starts: &[&str]| starts.iter().any(|start| name.starts_with(start));
        if matches!(name, "text-align" | "text-size-adjust") || starts(&["border-collapse"]) {
            None
        } else if name.ends_with("color") || starts(&["fill", "stroke", "gradient"]) {
            Some(Self::Color)
        } else if starts(&[
            "padding",
            "gap",
            "row-gap",
            "column-gap",
            "border-spacing",
            "space-",
        ]) {
            Some(Self::Spacing)
        } else if starts(&["border", "outline", "divide", "ring"]) {
            Some(Self::Shape)
        } else if starts(&[
            "transition",
            "animation",
            "duration",
            "ease",
            "enter",
            "exit",
        ]) {
            Some(Self::Motion)
        } else if starts(TYPE) {
            Some(Self::Type)
        } else if starts(EFFECTS) {
            Some(Self::Effects)
        } else {
            None
        }
    }
}

const TYPE: &[&str] = &[
    "font",
    "hyphens",
    "letter-spacing",
    "line-clamp",
    "line-height",
    "list-style",
    "-moz-osx-font",
    "text",
    "word-spacing",
];
const EFFECTS: &[&str] = &[
    "backdrop-filter",
    "background",
    "box-decoration",
    "box-shadow",
    "drop-shadow",
    "filter",
    "inset-shadow",
    "mask",
    "mix-blend",
    "opacity",
    "shadow",
];
