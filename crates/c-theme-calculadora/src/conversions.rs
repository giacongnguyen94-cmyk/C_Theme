//! Conversões de unidades — port da tabela `CATS` e de `ConvertValue` de
//! `src/calculadora/main.cpp`.
//!
//! 9 categorias, 55 unidades. A conversão linear é
//! `v * fator_de / fator_para` (fator = valor em unidades-base da categoria).
//! A Temperatura é a excepção: converte-se via Kelvin
//! (`C → K: +273.15`; `F → K: (v−32)·5/9 + 273.15`).
//! Ângulo usa graus como base (`rad` tem fator `180/π`, `grad` tem `0.9`).

use crate::engine::CalcError;

/// Uma unidade: nome em português, símbolo e fator para a unidade-base.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Unidade {
    pub nome: &'static str,
    pub simbolo: &'static str,
    /// Fator de conversão para a unidade-base da categoria.
    /// Temperatura: 0 (não usado — conversão especial via Kelvin).
    pub fator: f64,
}

/// Uma categoria de conversão (`struct Cat` no C++).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Categoria {
    pub nome: &'static str,
    pub unidades: &'static [Unidade],
}

macro_rules! u {
    ($nome:literal, $sim:literal, $f:expr) => {
        Unidade { nome: $nome, simbolo: $sim, fator: $f }
    };
}

/// `CATS` do C++ (nomes traduzidos por `Tr(...)` no original).
pub static CATEGORIAS: &[Categoria] = &[
    Categoria {
        nome: "Comprimento",
        unidades: &[
            u!("Metros", "m", 1.0),
            u!("Quilômetros", "km", 1000.0),
            u!("Centímetros", "cm", 0.01),
            u!("Milímetros", "mm", 0.001),
            u!("Milhas", "mi", 1609.344),
            u!("Jardas", "yd", 0.9144),
            u!("Pés", "ft", 0.3048),
            u!("Polegadas", "in", 0.0254),
            u!("Milhas Náuticas", "nmi", 1852.0),
        ],
    },
    Categoria {
        nome: "Massa",
        unidades: &[
            u!("Quilogramas", "kg", 1.0),
            u!("Gramas", "g", 0.001),
            u!("Miligramas", "mg", 1e-6),
            u!("Toneladas", "t", 1000.0),
            u!("Libras", "lb", 0.45359237),
            u!("Onças", "oz", 0.028349523125),
            u!("Stones", "st", 6.35029318),
        ],
    },
    Categoria {
        nome: "Temperatura",
        unidades: &[u!("Celsius", "°C", 0.0), u!("Fahrenheit", "°F", 0.0), u!("Kelvin", "K", 0.0)],
    },
    Categoria {
        nome: "Volume",
        unidades: &[
            u!("Litros", "L", 1.0),
            u!("Mililitros", "mL", 0.001),
            u!("Metros Cúbicos", "m³", 1000.0),
            u!("Galões (EUA)", "gal", 3.785411784),
            u!("Quartos (EUA)", "qt", 0.946352946),
            u!("Xícaras (EUA)", "xíc.", 0.2365882365),
            u!("Onças Fluidas (EUA)", "fl oz", 0.0295735295625),
            u!("Colheres de Sopa", "c. sopa", 0.01478676478125),
        ],
    },
    Categoria {
        nome: "Área",
        unidades: &[
            u!("Metros Quadrados", "m²", 1.0),
            u!("Quilômetros Quadrados", "km²", 1e6),
            u!("Hectares", "ha", 1e4),
            u!("Acres", "ac", 4046.8564224),
            u!("Pés Quadrados", "ft²", 0.09290304),
            u!("Centímetros Quadrados", "cm²", 1e-4),
        ],
    },
    Categoria {
        nome: "Velocidade",
        unidades: &[
            u!("Quilômetros por Hora", "km/h", 1.0 / 3.6),
            u!("Metros por Segundo", "m/s", 1.0),
            u!("Milhas por Hora", "mph", 0.44704),
            u!("Nós", "kn", 1852.0 / 3600.0),
        ],
    },
    Categoria {
        nome: "Tempo",
        unidades: &[
            u!("Segundos", "s", 1.0),
            u!("Minutos", "min", 60.0),
            u!("Horas", "h", 3600.0),
            u!("Dias", "d", 86400.0),
            u!("Semanas", "sem", 604800.0),
            u!("Anos", "anos", 31557600.0),
        ],
    },
    Categoria {
        nome: "Dados",
        unidades: &[
            u!("Bytes", "B", 1.0),
            u!("Bits", "bit", 0.125),
            u!("Kilobytes", "KB", 1e3),
            u!("Megabytes", "MB", 1e6),
            u!("Gigabytes", "GB", 1e9),
            u!("Terabytes", "TB", 1e12),
            u!("Kibibytes", "KiB", 1024.0),
            u!("Mebibytes", "MiB", 1048576.0),
            u!("Gibibytes", "GiB", 1073741824.0),
        ],
    },
    Categoria {
        nome: "Ângulo",
        unidades: &[
            u!("Graus", "°", 1.0),
            u!("Radianos", "rad", 180.0 / crate::engine::PI),
            u!("Grados", "grad", 0.9),
        ],
    },
];

/// Número total de unidades em `CATS` (55).
pub fn total_unidades() -> usize {
    CATEGORIAS.iter().map(|c| c.unidades.len()).sum()
}

/// Procura uma categoria pelo nome (ex. `"Comprimento"`).
pub fn categoria_por_nome(nome: &str) -> Option<&'static Categoria> {
    CATEGORIAS.iter().find(|c| c.nome == nome)
}

/// Procura uma unidade dentro da categoria, por símbolo ou por nome.
pub fn unidade_por_nome<'a>(cat: &'a Categoria, nome_ou_simbolo: &str) -> Option<&'a Unidade> {
    cat.unidades.iter().find(|u| u.simbolo == nome_ou_simbolo || u.nome == nome_ou_simbolo)
}

/// Conversão de temperatura via Kelvin — `ConvertValue` com `g_convCat == 2`.
/// Índices: 0 = Celsius, 1 = Fahrenheit, 2 = Kelvin.
pub fn converter_temperatura(v: f64, de: usize, para: usize) -> f64 {
    let k = match de {
        0 => v + 273.15,
        1 => (v - 32.0) * 5.0 / 9.0 + 273.15,
        _ => v,
    };
    match para {
        0 => k - 273.15,
        1 => (k - 273.15) * 9.0 / 5.0 + 32.0,
        _ => k,
    }
}

/// `ConvertValue(v)` por índices — como o C++ usa `g_convCat/g_convFrom/g_convTo`.
pub fn converter_por_indices(v: f64, cat: usize, de: usize, para: usize) -> Result<f64, CalcError> {
    let c = CATEGORIAS.get(cat).ok_or_else(|| CalcError::UnknownCategory(format!("índice {cat}")))?;
    if de >= c.unidades.len() || para >= c.unidades.len() {
        return Err(CalcError::UnknownUnit(format!("índice {de}→{para} em {}", c.nome)));
    }
    if cat == 2 {
        return Ok(converter_temperatura(v, de, para));
    }
    Ok(v * c.unidades[de].fator / c.unidades[para].fator)
}

/// Converte `valor` de `de` para `para` dentro da categoria `categoria`
/// (nomes de categoria e de unidade/símbolo em português).
pub fn converter(valor: f64, categoria: &str, de: &str, para: &str) -> Result<f64, CalcError> {
    let cat = categoria_por_nome(categoria)
        .ok_or_else(|| CalcError::UnknownCategory(categoria.to_string()))?;
    if cat.nome == "Temperatura" {
        let de_idx = cat.unidades.iter().position(|u| u.simbolo == de || u.nome == de)
            .ok_or_else(|| CalcError::UnknownUnit(de.to_string()))?;
        let para_idx = cat.unidades.iter().position(|u| u.simbolo == para || u.nome == para)
            .ok_or_else(|| CalcError::UnknownUnit(para.to_string()))?;
        return Ok(converter_temperatura(valor, de_idx, para_idx));
    }
    let u_de = unidade_por_nome(cat, de).ok_or_else(|| CalcError::UnknownUnit(de.to_string()))?;
    let u_para = unidade_por_nome(cat, para).ok_or_else(|| CalcError::UnknownUnit(para.to_string()))?;
    Ok(valor * u_de.fator / u_para.fator)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn aprox(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-9 * b.abs().max(1.0), "{a} != {b}");
    }

    #[test]
    fn contagens() {
        assert_eq!(CATEGORIAS.len(), 9);
        assert_eq!(total_unidades(), 55);
    }

    #[test]
    fn comprimento() {
        aprox(converter(1.0, "Comprimento", "km", "m").unwrap(), 1000.0);
        aprox(converter(1.0, "Comprimento", "mi", "m").unwrap(), 1609.344);
        aprox(converter(12.0, "Comprimento", "in", "ft").unwrap(), 1.0);
        aprox(converter(1.0, "Comprimento", "nmi", "m").unwrap(), 1852.0);
    }

    #[test]
    fn massa() {
        aprox(converter(1.0, "Massa", "kg", "g").unwrap(), 1000.0);
        aprox(converter(1.0, "Massa", "lb", "kg").unwrap(), 0.45359237);
        aprox(converter(1.0, "Massa", "oz", "g").unwrap(), 28.349523125);
        aprox(converter(1.0, "Massa", "st", "kg").unwrap(), 6.35029318);
    }

    #[test]
    fn temperatura() {
        aprox(converter(0.0, "Temperatura", "°C", "°F").unwrap(), 32.0);
        aprox(converter(100.0, "Temperatura", "°C", "K").unwrap(), 373.15);
        aprox(converter(32.0, "Temperatura", "°F", "°C").unwrap(), 0.0);
        aprox(converter(273.15, "Temperatura", "K", "°C").unwrap(), 0.0);
        aprox(converter(-40.0, "Temperatura", "°C", "°F").unwrap(), -40.0);
    }

    #[test]
    fn volume() {
        aprox(converter(1.0, "Volume", "L", "mL").unwrap(), 1000.0);
        aprox(converter(1.0, "Volume", "gal", "L").unwrap(), 3.785411784);
        aprox(converter(1.0, "Volume", "m³", "L").unwrap(), 1000.0);
        aprox(converter(8.0, "Volume", "fl oz", "xíc.").unwrap(), 1.0);
    }

    #[test]
    fn area() {
        aprox(converter(1.0, "Área", "ha", "m²").unwrap(), 10000.0);
        aprox(converter(1.0, "Área", "ac", "m²").unwrap(), 4046.8564224);
        aprox(converter(1.0, "Área", "km²", "ha").unwrap(), 100.0);
    }

    #[test]
    fn velocidade() {
        aprox(converter(36.0, "Velocidade", "km/h", "m/s").unwrap(), 10.0);
        aprox(converter(1.0, "Velocidade", "mph", "m/s").unwrap(), 0.44704);
        aprox(converter(1.0, "Velocidade", "kn", "m/s").unwrap(), 1852.0 / 3600.0);
    }

    #[test]
    fn tempo() {
        aprox(converter(1.0, "Tempo", "h", "s").unwrap(), 3600.0);
        aprox(converter(1.0, "Tempo", "sem", "s").unwrap(), 604800.0);
        aprox(converter(1.0, "Tempo", "anos", "d").unwrap(), 365.25);
        aprox(converter(90.0, "Tempo", "min", "h").unwrap(), 1.5);
    }

    #[test]
    fn dados() {
        aprox(converter(1.0, "Dados", "KB", "B").unwrap(), 1000.0);
        aprox(converter(1.0, "Dados", "MiB", "B").unwrap(), 1048576.0);
        aprox(converter(8.0, "Dados", "bit", "B").unwrap(), 1.0);
        aprox(converter(1.0, "Dados", "GiB", "MiB").unwrap(), 1024.0);
    }

    #[test]
    fn angulo() {
        aprox(converter(180.0, "Ângulo", "°", "rad").unwrap(), crate::engine::PI);
        aprox(converter(90.0, "Ângulo", "°", "grad").unwrap(), 100.0);
        aprox(converter(1.0, "Ângulo", "rad", "°").unwrap(), 180.0 / crate::engine::PI);
    }

    #[test]
    fn erros_e_indices() {
        assert!(matches!(converter(1.0, "Peso", "kg", "g"), Err(CalcError::UnknownCategory(_))));
        assert!(matches!(converter(1.0, "Massa", "kg", "litros"), Err(CalcError::UnknownUnit(_))));
        aprox(converter_por_indices(1.0, 0, 1, 0).unwrap(), 1000.0); // km -> m
        aprox(converter_por_indices(0.0, 2, 0, 1).unwrap(), 32.0); // 0°C -> °F
        assert!(converter_por_indices(1.0, 99, 0, 0).is_err());
    }
}
