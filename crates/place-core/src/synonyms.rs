//! Small English/Spanish word groups so `panel oscuro` also finds `dark dashboard`.

const GROUPS: &[&[&str]] = &[
    &["dark", "oscuro", "oscura", "night", "noche"],
    &["light", "claro", "clara"],
    &["dashboard", "panel", "tablero"],
    &[
        "analytics",
        "analitica",
        "analiticas",
        "metrics",
        "metricas",
    ],
    &[
        "chart", "charts", "graph", "grafica", "graficas", "grafico", "graficos",
    ],
    &["landing", "aterrizaje"],
    &["login", "signin", "signup", "auth", "acceso", "registro"],
    &["pricing", "precios", "precio", "plans", "planes"],
    &["button", "buttons", "boton", "botones"],
    &["card", "cards", "tarjeta", "tarjetas"],
    &["table", "tabla", "tablas"],
    &["form", "forms", "formulario", "formularios"],
    &["sidebar", "lateral"],
    &["navbar", "nav", "navigation", "navegacion", "menu"],
    &["glass", "glassmorphism", "vidrio", "cristal"],
    &["minimal", "minimalist", "minimalista", "minimalismo"],
    &[
        "gradient",
        "gradients",
        "degradado",
        "degradados",
        "gradiente",
    ],
    &["mobile", "movil", "celular", "phone", "ios", "android"],
    &["shop", "store", "ecommerce", "tienda"],
    &["finance", "fintech", "finanzas", "banking", "banco", "bank"],
    &["settings", "ajustes", "configuracion"],
    &["profile", "perfil"],
    &["calendar", "calendario"],
    &["map", "mapa"],
    &["animation", "animated", "animacion", "motion"],
    &["illustration", "ilustracion", "ilustraciones"],
    &["typography", "tipografia"],
    &["colorful", "colorido", "vibrant", "vibrante"],
    &["red", "rojo", "roja"],
    &["orange", "naranja"],
    &["yellow", "amarillo", "amarilla"],
    &["green", "verde"],
    &["teal", "cyan", "turquesa", "cian"],
    &["blue", "azul"],
    &["purple", "violet", "morado", "morada", "violeta", "lila"],
    &["pink", "rosa", "rosado"],
    &["brown", "cafe", "marron"],
    &["black", "negro", "negra"],
    &["white", "blanco", "blanca"],
    &["gray", "grey", "gris"],
];

/// Lowercases and removes the accents used in Spanish.
pub fn fold(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'ä' | 'â' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            c => c,
        })
        .collect()
}

/// The word itself first, then every other word that means the same.
pub fn expand(word: &str) -> Vec<String> {
    let w = fold(word);
    let mut out = vec![w.clone()];
    for g in GROUPS.iter().filter(|g| g.contains(&w.as_str())) {
        for s in g.iter().filter(|s| **s != w) {
            if !out.iter().any(|o| o == s) {
                out.push(s.to_string());
            }
        }
    }
    out
}
