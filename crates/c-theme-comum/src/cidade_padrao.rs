//! Cidade padrão por fuso horário — porte de `src/comum/cidade_padrao.h`.
//!
//! A tabela (51 fusos → cidade/lat/lon) e a procura são lógica pura
//! ([`padrao_para_tz`]). A leitura do fuso atual usa
//! `GetDynamicTimeZoneInformation` (Win32) no alvo Windows; noutros alvos
//! [`padrao`] devolve o default (Londres), como o C++ quando a API falha.

/// Uma entrada da tabela: chave de fuso do Windows + cidade + lat/lon
/// (strings, exatamente como no C++).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cidade {
    /// `TimeZoneKeyName` do Windows (p. ex. `"GMT Standard Time"`).
    pub tz: &'static str,
    /// Nome da cidade.
    pub nome: &'static str,
    /// Latitude como string (p. ex. `"51.5072"`).
    pub lat: &'static str,
    /// Longitude como string (p. ex. `"-0.1276"`).
    pub lon: &'static str,
}

/// Default do C++ quando nada corresponde: Londres.
pub const PADRAO_LONDRES: Cidade = Cidade {
    tz: "GMT Standard Time",
    nome: "London",
    lat: "51.5072",
    lon: "-0.1276",
};

/// A tabela completa de `cidade::Padrao`, na ordem do header original.
pub static TABELA: &[Cidade] = &[
    Cidade { tz: "E. South America Standard Time", nome: "Campinas", lat: "-22.9056", lon: "-47.0608" },
    Cidade { tz: "SA Eastern Standard Time", nome: "Fortaleza", lat: "-3.7319", lon: "-38.5267" },
    Cidade { tz: "Bahia Standard Time", nome: "Salvador", lat: "-12.9777", lon: "-38.5016" },
    Cidade { tz: "Tocantins Standard Time", nome: "Palmas", lat: "-10.1844", lon: "-48.3336" },
    Cidade { tz: "SA Western Standard Time", nome: "Manaus", lat: "-3.1190", lon: "-60.0217" },
    Cidade { tz: "Central Brazilian Standard Time", nome: "Cuiabá", lat: "-15.6014", lon: "-56.0979" },
    Cidade { tz: "Argentina Standard Time", nome: "Buenos Aires", lat: "-34.6037", lon: "-58.3816" },
    Cidade { tz: "Pacific SA Standard Time", nome: "Santiago", lat: "-33.4489", lon: "-70.6693" },
    Cidade { tz: "SA Pacific Standard Time", nome: "Bogotá", lat: "4.7110", lon: "-74.0721" },
    Cidade { tz: "Venezuela Standard Time", nome: "Caracas", lat: "10.4806", lon: "-66.9036" },
    Cidade { tz: "Central Standard Time (Mexico)", nome: "Ciudad de México", lat: "19.4326", lon: "-99.1332" },
    Cidade { tz: "Eastern Standard Time", nome: "New York", lat: "40.7128", lon: "-74.0060" },
    Cidade { tz: "Central Standard Time", nome: "Chicago", lat: "41.8781", lon: "-87.6298" },
    Cidade { tz: "Mountain Standard Time", nome: "Denver", lat: "39.7392", lon: "-104.9903" },
    Cidade { tz: "US Mountain Standard Time", nome: "Phoenix", lat: "33.4484", lon: "-112.0740" },
    Cidade { tz: "Pacific Standard Time", nome: "Los Angeles", lat: "34.0522", lon: "-118.2437" },
    Cidade { tz: "Alaskan Standard Time", nome: "Anchorage", lat: "61.2181", lon: "-149.9003" },
    Cidade { tz: "Hawaiian Standard Time", nome: "Honolulu", lat: "21.3069", lon: "-157.8583" },
    Cidade { tz: "Atlantic Standard Time", nome: "Halifax", lat: "44.6488", lon: "-63.5752" },
    Cidade { tz: "GMT Standard Time", nome: "London", lat: "51.5072", lon: "-0.1276" },
    Cidade { tz: "Greenwich Standard Time", nome: "Reykjavík", lat: "64.1466", lon: "-21.9426" },
    Cidade { tz: "W. Europe Standard Time", nome: "Berlin", lat: "52.5200", lon: "13.4050" },
    Cidade { tz: "Romance Standard Time", nome: "Paris", lat: "48.8566", lon: "2.3522" },
    Cidade { tz: "Central Europe Standard Time", nome: "Budapest", lat: "47.4979", lon: "19.0402" },
    Cidade { tz: "Central European Standard Time", nome: "Warszawa", lat: "52.2297", lon: "21.0122" },
    Cidade { tz: "GTB Standard Time", nome: "Athens", lat: "37.9838", lon: "23.7275" },
    Cidade { tz: "FLE Standard Time", nome: "Kyiv", lat: "50.4501", lon: "30.5234" },
    Cidade { tz: "E. Europe Standard Time", nome: "Chișinău", lat: "47.0105", lon: "28.8638" },
    Cidade { tz: "Turkey Standard Time", nome: "İstanbul", lat: "41.0082", lon: "28.9784" },
    Cidade { tz: "Russian Standard Time", nome: "Moscow", lat: "55.7558", lon: "37.6173" },
    Cidade { tz: "Israel Standard Time", nome: "Jerusalem", lat: "31.7683", lon: "35.2137" },
    Cidade { tz: "Egypt Standard Time", nome: "Cairo", lat: "30.0444", lon: "31.2357" },
    Cidade { tz: "South Africa Standard Time", nome: "Johannesburg", lat: "-26.2041", lon: "28.0473" },
    Cidade { tz: "W. Central Africa Standard Time", nome: "Lagos", lat: "6.5244", lon: "3.3792" },
    Cidade { tz: "E. Africa Standard Time", nome: "Nairobi", lat: "-1.2921", lon: "36.8219" },
    Cidade { tz: "Arab Standard Time", nome: "Riyadh", lat: "24.7136", lon: "46.6753" },
    Cidade { tz: "Arabian Standard Time", nome: "Dubai", lat: "25.2048", lon: "55.2708" },
    Cidade { tz: "Iran Standard Time", nome: "Tehran", lat: "35.6892", lon: "51.3890" },
    Cidade { tz: "Pakistan Standard Time", nome: "Karachi", lat: "24.8607", lon: "67.0011" },
    Cidade { tz: "India Standard Time", nome: "Mumbai", lat: "19.0760", lon: "72.8777" },
    Cidade { tz: "Bangladesh Standard Time", nome: "Dhaka", lat: "23.8103", lon: "90.4125" },
    Cidade { tz: "SE Asia Standard Time", nome: "Bangkok", lat: "13.7563", lon: "100.5018" },
    Cidade { tz: "Singapore Standard Time", nome: "Singapore", lat: "1.3521", lon: "103.8198" },
    Cidade { tz: "China Standard Time", nome: "Beijing", lat: "39.9042", lon: "116.4074" },
    Cidade { tz: "Taipei Standard Time", nome: "Taipei", lat: "25.0330", lon: "121.5654" },
    Cidade { tz: "Korea Standard Time", nome: "Seoul", lat: "37.5665", lon: "126.9780" },
    Cidade { tz: "Tokyo Standard Time", nome: "Tokyo", lat: "35.6762", lon: "139.6503" },
    Cidade { tz: "W. Australia Standard Time", nome: "Perth", lat: "-31.9505", lon: "115.8605" },
    Cidade { tz: "AUS Eastern Standard Time", nome: "Sydney", lat: "-33.8688", lon: "151.2093" },
    Cidade { tz: "E. Australia Standard Time", nome: "Brisbane", lat: "-27.4698", lon: "153.0251" },
    Cidade { tz: "New Zealand Standard Time", nome: "Auckland", lat: "-36.8485", lon: "174.7633" },
];

/// `cidade::Padrao` sem o Win32: a cidade da tabela para a chave de fuso
/// `tz`, ou Londres quando não há correspondência.
pub fn padrao_para_tz(tz: &str) -> Cidade {
    TABELA
        .iter()
        .find(|c| c.tz == tz)
        .copied()
        .unwrap_or(PADRAO_LONDRES)
}

/// `cidade::Padrao()` — lê o fuso atual do sistema (Win32) e procura na
/// tabela; sem correspondência (ou sem API) devolve Londres.
#[cfg(windows)]
pub fn padrao() -> Cidade {
    use windows::Win32::System::Time::{GetDynamicTimeZoneInformation, DYNAMIC_TIME_ZONE_INFORMATION};
    unsafe {
        let mut d = DYNAMIC_TIME_ZONE_INFORMATION::default();
        // TIME_ZONE_ID_INVALID = 0xFFFFFFFF.
        if GetDynamicTimeZoneInformation(&mut d) == 0xFFFF_FFFF {
            return PADRAO_LONDRES;
        }
        let fim = d
            .TimeZoneKeyName
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(d.TimeZoneKeyName.len());
        let tz = String::from_utf16_lossy(&d.TimeZoneKeyName[..fim]);
        padrao_para_tz(&tz)
    }
}

/// Fora do Windows não há `GetDynamicTimeZoneInformation` — devolve o
/// default (Londres), como o C++ quando a API falha.
#[cfg(not(windows))]
pub fn padrao() -> Cidade {
    PADRAO_LONDRES
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabela_completa_e_procura() {
        assert_eq!(TABELA.len(), 51);
        assert_eq!(
            padrao_para_tz("Tokyo Standard Time"),
            Cidade { tz: "Tokyo Standard Time", nome: "Tokyo", lat: "35.6762", lon: "139.6503" }
        );
        assert_eq!(
            padrao_para_tz("E. South America Standard Time").nome,
            "Campinas"
        );
        assert_eq!(padrao_para_tz("Fuso Inexistente"), PADRAO_LONDRES);
        assert_eq!(padrao_para_tz(""), PADRAO_LONDRES);
        // Sem chaves duplicadas.
        let mut tzs: Vec<&str> = TABELA.iter().map(|c| c.tz).collect();
        tzs.sort_unstable();
        tzs.dedup();
        assert_eq!(tzs.len(), TABELA.len());
        // Lat/lon são números válidos.
        for c in TABELA {
            assert!(c.lat.parse::<f64>().is_ok(), "{} lat={}", c.nome, c.lat);
            assert!(c.lon.parse::<f64>().is_ok(), "{} lon={}", c.nome, c.lon);
        }
    }

    #[test]
    fn padrao_default() {
        assert_eq!(padrao().nome, PADRAO_LONDRES.nome);
    }
}
