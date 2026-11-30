//! Settings pages — port of `src/ajustes/paginas.cpp` (`aj::Page` /
//! `aj::Group` / `aj::Row` from `src/ajustes/ajustes.h`).
//!
//! A page is a list of groups; a group is a titled card of rows.
//! Row kinds mirror the original's builders: toggles, sliders,
//! radio choices, info rows and actions. Values live in the
//! settings store (`HashMap<String, String>`, `key=value` file) owned
//! by `main.rs`; the Wi-Fi network list is dynamic and comes from
//! `radios::wifi_networks()`.

/// A row inside a settings group.
#[derive(Clone, Debug)]
pub enum Row {
    /// On/off switch. Value in the store: `"1"` / `"0"`.
    Toggle { label: &'static str, desc: &'static str, key: &'static str },
    /// Slider 0..=100. Value in the store: integer percent.
    Slider { label: &'static str, key: &'static str },
    /// Radio choice. Value in the store: the selected option index.
    Choice { label: &'static str, options: Vec<&'static str>, key: &'static str },
    /// Static label + value. `key` starting with `"sys:"` is filled
    /// from `sistema::gather()` by the view.
    Info { label: &'static str, value: &'static str, key: &'static str },
    /// Button row. `action` names what the view should do.
    Action { label: &'static str, action: &'static str },
}

/// A titled card of rows.
#[derive(Clone, Debug)]
pub struct Group {
    pub title: &'static str,
    pub rows: Vec<Row>,
}

/// A settings page: id, sidebar title, section, groups.
#[derive(Clone, Debug)]
pub struct Page {
    pub id: &'static str,
    pub title: &'static str,
    pub section: &'static str,
    pub groups: Vec<Group>,
}

/// All pages, in sidebar order. Mirrors the page list from
/// `src/ajustes/main.cpp` / `paginas.cpp`.
pub fn pages() -> Vec<Page> {
    vec![
        Page {
            id: "wifi",
            title: "Wi-Fi",
            section: "Rede",
            groups: vec![
                Group {
                    title: "Wi-Fi",
                    rows: vec![
                        Row::Toggle { label: "Wi-Fi", desc: "Ativar ou desativar a rede sem fio", key: "wifi_on" },
                        Row::Action { label: "Atualizar redes", action: "wifi_refresh" },
                    ],
                },
                Group {
                    title: "Redes conhecidas",
                    rows: vec![Row::Info {
                        label: "Redes",
                        value: "—",
                        key: "wifi_list",
                    }],
                },
            ],
        },
        Page {
            id: "bluetooth",
            title: "Bluetooth",
            section: "Rede",
            groups: vec![Group {
                title: "Bluetooth",
                rows: vec![
                    Row::Toggle { label: "Bluetooth", desc: "Ativar ou desativar o Bluetooth", key: "bt_on" },
                    Row::Info {
                        label: "Dispositivos",
                        value: "Busca por Bluetooth não portada (ver radios.rs)",
                        key: "bt_info",
                    },
                ],
            }],
        },
        Page {
            id: "som",
            title: "Som",
            section: "Sistema",
            groups: vec![
                Group {
                    title: "Saída",
                    rows: vec![
                        Row::Slider { label: "Volume", key: "volume" },
                        Row::Toggle { label: "Mudo", desc: "Silenciar toda a saída de áudio", key: "mute" },
                    ],
                },
                Group {
                    title: "Dispositivo de saída",
                    rows: vec![Row::Choice {
                        label: "Saída",
                        options: vec!["Alto-falantes", "Fones de ouvido"],
                        key: "saida",
                    }],
                },
            ],
        },
        Page {
            id: "tela",
            title: "Tela",
            section: "Sistema",
            groups: vec![
                Group {
                    title: "Aparência",
                    rows: vec![Row::Choice {
                        label: "Aparência",
                        options: vec!["Claro", "Escuro", "Automático"],
                        key: "aparencia",
                    }],
                },
                Group {
                    title: "Brilho e escala",
                    rows: vec![
                        Row::Slider { label: "Brilho", key: "brilho" },
                        Row::Choice {
                            label: "Escala",
                            options: vec!["100%", "125%", "150%"],
                            key: "escala",
                        },
                    ],
                },
            ],
        },
        Page {
            id: "papel",
            title: "Papel de Parede",
            section: "Sistema",
            groups: vec![Group {
                title: "Papel de Parede",
                rows: vec![Row::Choice {
                    label: "Estilo",
                    options: vec!["Dinâmico", "Claro", "Escuro", "Cor sólida"],
                    key: "papel_estilo",
                }],
            }],
        },
        Page {
            id: "bateria",
            title: "Bateria",
            section: "Sistema",
            groups: vec![Group {
                title: "Bateria",
                rows: vec![
                    Row::Info { label: "Carga", value: "—", key: "sys:battery" },
                    Row::Info { label: "Fonte", value: "—", key: "sys:power" },
                ],
            }],
        },
        Page {
            id: "usuarios",
            title: "Usuários",
            section: "Geral",
            groups: vec![Group {
                title: "Usuário atual",
                rows: vec![
                    Row::Info { label: "Nome", value: "—", key: "sys:user" },
                    Row::Info { label: "Computador", value: "—", key: "sys:computer" },
                ],
            }],
        },
        Page {
            id: "impressoras",
            title: "Impressoras",
            section: "Geral",
            groups: vec![Group {
                title: "Impressoras",
                rows: vec![Row::Info {
                    label: "Impressoras",
                    value: "Enumeração de impressoras não portada",
                    key: "printers_info",
                }],
            }],
        },
        Page {
            id: "sobre",
            title: "Sobre",
            section: "Geral",
            groups: vec![Group {
                title: "Sobre este computador",
                rows: vec![
                    Row::Info { label: "Computador", value: "—", key: "sys:computer" },
                    Row::Info { label: "Usuário", value: "—", key: "sys:user" },
                    Row::Info { label: "Processadores", value: "—", key: "sys:cpus" },
                    Row::Info { label: "Memória", value: "—", key: "sys:ram" },
                    Row::Info { label: "Tempo ligado", value: "—", key: "sys:uptime" },
                ],
            }],
        },
    ]
}

/// Sidebar entries: (section, page id, title), in order.
pub fn sidebar_items(pages: &[Page]) -> Vec<(&'static str, &'static str, &'static str)> {
    pages.iter().map(|p| (p.section, p.id, p.title)).collect()
}

/// Index of the page with this id, if any.
pub fn page_index_for(pages: &[Page], id: &str) -> Option<usize> {
    pages.iter().position(|p| p.id == id)
}

/// Default values for the settings store.
pub fn defaults() -> Vec<(&'static str, &'static str)> {
    vec![
        ("wifi_on", "1"),
        ("bt_on", "0"),
        ("volume", "70"),
        ("mute", "0"),
        ("saida", "0"),
        ("aparencia", "2"),
        ("brilho", "80"),
        ("escala", "0"),
        ("papel_estilo", "0"),
    ]
}
