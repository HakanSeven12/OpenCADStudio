//! Polish command names, as typed in Polish CAD programs (LINIA, ROZCIĄGNIJ,
//! ODSUŃ…). They resolve only while the interface is in Polish, after the
//! user's aliases, so they never take a name away from anyone else.
//!
//! A name may be typed with or without its Polish letters (ROZCIAGNIJ), or
//! shortened to its first three or more letters when only one command starts
//! that way (ROZC → STRETCH).

/// Polish name → command. Sorted by name; a leading `-` is the command-line
/// form, as in English.
pub const NAMES: &[(&str, &str)] = &[
    ("-ARKUSZ", "-LAYOUT"),
    ("-ATRDEF", "-ATTDEF"),
    ("-ATRRED", "-ATTEDIT"),
    ("-BLOK", "-BLOCK"),
    ("-CZYŚĆ", "-PURGE"),
    ("-DOPASOBR", "-IMAGEADJUST"),
    ("-GKRESKUJ", "HATCH"),
    ("-HIPERŁĄCZE", "-HYPERLINK"),
    ("-JEDN", "UNITS"),
    ("-KRESKUJ", "HATCH"),
    ("-KREŚL", "-PLOT"),
    ("-NFRAGM", "PAN"),
    ("-NNAZWA", "-RENAME"),
    ("-OBIEKT", "OSNAP"),
    ("-OBRAZ", "IMAGE"),
    ("-OBWIEDNIA", "BOUNDARY"),
    ("-ODNEDYCJA", "-REFEDIT"),
    ("-ODNOŚNIK", "-XREF"),
    ("-PISZBLOK", "-WBLOCK"),
    ("-RODZLIN", "LINETYPE"),
    ("-STYL", "-STYLE"),
    ("-SZYK", "ARRAY"),
    ("-WARSTWA", "-LAYER"),
    ("-WIDOK", "-VIEW"),
    ("-WSTAW", "-INSERT"),
    ("-WTEKST", "MTEXT"),
    ("-WYMSTYL", "-DIMSTYLE"),
    ("3DORBITA", "3DORBIT"),
    ("3DSZYK", "3DARRAY"),
    ("3WPLINIA", "3DPOLY"),
    ("3WPOW", "3DFACE"),
    ("ATRDEF", "ATTDEF"),
    ("ATRRED", "ATTEDIT"),
    ("ATRSYN", "ATTSYNC"),
    ("ATRWID", "ATTDISP"),
    ("ATRWYC", "ATTEXT"),
    ("BAZA", "BASE"),
    ("BLOK", "BLOCK"),
    ("COFAJ", "UNDO"),
    ("CZYŚĆ", "PURGE"),
    ("DGNDOPAS", "DGNADJUST"),
    ("DGNPRZYT", "DGNCLIP"),
    ("DOCZEPWYMIAR", "DIMREASSOCIATE"),
    ("DOPASOBR", "IMAGEADJUST"),
    ("DOPASUJ", "ALIGN"),
    ("DOŁĄCZ", "XATTACH"),
    ("DOŁĄCZCHMURĘPUN", "POINTCLOUDATTACH"),
    ("DOŁĄCZOBR", "IMAGEATTACH"),
    ("DWFDOPAS", "DWFADJUST"),
    ("DWFPRZYTNIJ", "DWFCLIP"),
    ("DWIDOK", "DVIEW"),
    ("EDKRESK", "HATCHEDIT"),
    ("EDPLIN", "PEDIT"),
    ("EDSPLAJN", "SPLINEDIT"),
    ("EDWTEKST", "TEXTEDIT"),
    ("EDYTUJSZYK", "ARRAYEDIT"),
    ("EKSPORT", "EXPORT"),
    ("ELIPSA", "ELLIPSE"),
    ("FAZUJ", "CHAMFER"),
    ("FILTR", "FILTER"),
    ("GKRESKUJ", "HATCH"),
    ("GRANICE", "LIMITS"),
    ("GRUPA", "GROUP"),
    ("GRUPUJBEZNAZWY", "GROUP"),
    ("HIPERŁĄCZE", "HYPERLINK"),
    ("ILOCZYN", "INTERSECT"),
    ("INFO", "ABOUT"),
    ("IZO", "ISOPLANE"),
    ("JEDN", "UNITS"),
    ("KALK", "CAL"),
    ("KALKULATOR", "QUICKCALC"),
    ("KLIN", "WEDGE"),
    ("KOLOR", "COLOR"),
    ("KOPIUJ", "COPY"),
    ("KOPIUJBAZA", "COPYBASE"),
    ("KOPIUJ_S", "COPYCLIP"),
    ("KRESKUJ", "HATCH"),
    ("KREŚL", "PLOT"),
    ("LINIA", "LINE"),
    ("LINWYMSKR", "DIMJOGLINE"),
    ("LISTA", "LIST"),
    ("LODNIES", "LEADER"),
    ("LUSTRO", "MIRROR"),
    ("LUW", "UCS"),
    ("MENATR", "BATTMAN"),
    ("MENLUW", "UCS"),
    ("MLINIA", "MLINE"),
    ("MODEL", "MSPACE"),
    ("NFRAGM", "PAN"),
    ("NNAZWA", "RENAME"),
    ("NOWY", "NEW"),
    ("NZAPISZ", "SAVEAS"),
    ("OBIEKT", "OSNAP"),
    ("OBRAZ", "IMAGE"),
    ("OBRÓĆ", "ROTATE"),
    ("OBSZAR", "SOLID"),
    ("OBWIEDNIA", "BOUNDARY"),
    ("ODCZEPWYMIAR", "DIMDISASSOCIATE"),
    ("ODDAJ", "OOPS"),
    ("ODLEG", "DIST"),
    ("ODNEDYCJA", "REFEDIT"),
    ("ODNOŚNIK", "XREF"),
    ("ODNUSTAW", "REFSET"),
    ("ODNWIELO", "MLEADER"),
    ("ODNWIELOEDYCJA", "MLEADEREDIT"),
    ("ODNWIELOSTYL", "MLEADERSTYLE"),
    ("ODNZAMKNIJ", "REFCLOSE"),
    ("ODSUŃ", "OFFSET"),
    ("ODTEKST", "DDEDIT"),
    ("ODTPUNKT", "DDPTYPE"),
    ("ODTWÓRZ", "REDO"),
    ("OKRĄG", "CIRCLE"),
    ("OLE_P", "OLELINKS"),
    ("OPCJE", "OPTIONS"),
    ("OPISAKTUAL", "ANNOUPDATE"),
    ("OPISRESET", "ANNORESET"),
    ("OPUBLIKUJ", "PUBLISH"),
    ("ORTO", "ORTHO"),
    ("OTWÓRZ", "OPEN"),
    ("OTWÓRZODN", "XOPEN"),
    ("PALETYNARZĘDZI", "TOOLPALETTES"),
    ("PALETYNARZĘDZIZAMKNIJ", "TOOLPALETTESCLOSE"),
    ("PAPIER", "PSPACE"),
    ("PASEKWIĘZÓW", "CONSTRAINTBAR"),
    ("PDFDOPAS", "PDFADJUST"),
    ("PDFEKSPORT", "EXPORTPDF"),
    ("PDFPRZYTNIJ", "PDFCLIP"),
    ("PIERŚCIEŃ", "DONUT"),
    ("PISOWNIA", "SPELL"),
    ("PISZBLOK", "WBLOCK"),
    ("PLIKHISTNIE", "LOGFILEOFF"),
    ("PLIKHISTTAK", "LOGFILEON"),
    ("PLINIA", "PLINE"),
    ("PODZIEL", "DIVIDE"),
    ("POKAZ", "SCRIPT"),
    ("POLE", "AREA"),
    ("POLEDANYCH", "FIELD"),
    ("POMOC", "HELP"),
    ("PORZWYŚ", "DRAWORDER"),
    ("POŁĄCZ", "JOIN"),
    ("POŁĄCZENIE", "BLEND"),
    ("PROSTA", "XLINE"),
    ("PROSTOK", "RECTANG"),
    ("PRZEDŁUŻ", "LENGTHEN"),
    ("PRZEKR", "REVOLVE"),
    ("PRZEKRÓJ", "SECTION"),
    ("PRZEKRĘĆ", "REVOLVE"),
    ("PRZENIKANIE", "INTERFERE"),
    ("PRZERWIJ", "BREAK"),
    ("PRZERWIJWPUNKCIE", "BREAKATPOINT"),
    ("PRZERWYMIAR", "DIMBREAK"),
    ("PRZERYS", "REDRAW"),
    ("PRZERYSW", "REDRAWALL"),
    ("PRZESTRZWYM", "DIMSPACE"),
    ("PRZESUŃ", "MOVE"),
    ("PRZEZROCZYSTOŚĆ", "TRANSPARENCY"),
    ("PRZYTNIJ", "CLIP"),
    ("PRZYTOBR", "IMAGECLIP"),
    ("PRZYTODN", "XCLIP"),
    ("PRZYTRZUT", "VPCLIP"),
    ("PUNKT", "POINT"),
    ("PÓŁPROSTA", "RAY"),
    ("PŁAT", "SLICE"),
    ("REGENW", "REGENALL"),
    ("REZYGNUJ", "QUIT"),
    ("RLSKALA", "LTSCALE"),
    ("RODZLIN", "LINETYPE"),
    ("ROZBIJ", "EXPLODE"),
    ("ROZCIĄGNIJ", "STRETCH"),
    ("RWARSTWA", "VPLAYER"),
    ("RZUTNIE", "VPORTS"),
    ("RZUTPŁASKI", "FLATSHOT"),
    ("RÓŻNICA", "SUBTRACT"),
    ("SIATKARYS", "GRID"),
    ("SKALA", "SCALE"),
    ("SKALAOBIEKTU", "OBJECTSCALE"),
    ("SKOK", "SNAP"),
    ("SLODNIES", "QLEADER"),
    ("SNOWY", "QNEW"),
    ("SPLAJN", "SPLINE"),
    ("STYL", "STYLE"),
    ("STYLCIENIOWANIA", "SHADEMODE"),
    ("STYLTABELI", "TABLESTYLE"),
    ("STYLWYDRUKU", "PLOTSTYLE"),
    ("SUMA", "UNION"),
    ("SWYMIAR", "QDIM"),
    ("SZAPISZ", "QSAVE"),
    ("SZERLIN", "LWEIGHT"),
    ("SZKICUJ", "SKETCH"),
    ("SZYBKIEWŁAŚCIWOŚCI", "QUICKPROPERTIES"),
    ("SZYK", "ARRAY"),
    ("SZYKBIEGUN", "ARRAYPOLAR"),
    ("SZYKPROST", "ARRAYRECT"),
    ("TABELA", "TABLE"),
    ("TEKST", "TEXT"),
    ("TOLERANCJA", "TOLERANCE"),
    ("TRASA", "TRACE"),
    ("UAKTUALNIJPOLADANYCH", "UPDATEFIELD"),
    ("UKRYJ", "HIDE"),
    ("USTAWIENIARYS", "DSETTINGS"),
    ("USTAWIENIASTR", "PAGESETUP"),
    ("USTAWIENIASTRWE", "PSETUPIN"),
    ("USTJAKWAR", "SETBYLAYER"),
    ("USUŃ", "ERASE"),
    ("USUŃWIĘZY", "DELCONSTRAINT"),
    ("UTNIJ", "TRIM"),
    ("UZGWŁAŚCIWOŚCI", "MATCHPROP"),
    ("WALEC", "CYLINDER"),
    ("WARSTAN", "LAYERSTATE"),
    ("WARSTWA", "LAYER"),
    ("WARSTWKONWERT", "LAYTRANS"),
    ("WARZMAKT", "LAYMCUR"),
    ("WCZYTAJAPL", "APPLOAD"),
    ("WCZYTAJCUI", "CUILOAD"),
    ("WIDOK", "VIEW"),
    ("WIELE", "MULTIPLE"),
    ("WIELOBOK", "POLYGON"),
    ("WIELOLODNDOPASUJ", "MLEADERALIGN"),
    ("WIELOLODNZBIERZ", "MLEADERCOLLECT"),
    ("WKLEJ", "PASTECLIP"),
    ("WKLEJBLOK", "PASTEBLOCK"),
    ("WKLEJORYG", "PASTEORIG"),
    ("WKLEJ_S", "PASTESPEC"),
    ("WMFWE", "WMFIN"),
    ("WSTAW", "INSERT"),
    ("WSTAWOBJ", "INSERTOBJ"),
    ("WSTĄŻKA", "RIBBON"),
    ("WSTĄŻKAZAMKNIJ", "RIBBONCLOSE"),
    ("WTEKST", "MTEXT"),
    ("WWIDOK", "MVIEW"),
    ("WWSTAW", "MINSERT"),
    ("WYCIĄGNIJ", "EXTRUDE"),
    ("WYDŁUŻ", "EXTEND"),
    ("WYMBAZA", "DIMBASELINE"),
    ("WYMCENTRUM", "DIMCENTER"),
    ("WYMEDTEKST", "DIMTEDIT"),
    ("WYMEDYCJA", "DIMEDIT"),
    ("WYMIAR", "DIM"),
    ("WYMKĄTOWY", "DIMANGULAR"),
    ("WYMLINIOWY", "DIMLINEAR"),
    ("WYMNORMALNY", "DIMALIGNED"),
    ("WYMPROMIEŃ", "DIMRADIUS"),
    ("WYMSKRÓCONY", "DIMJOGGED"),
    ("WYMSPR", "DIMINSPECT"),
    ("WYMSTYL", "DIMSTYLE"),
    ("WYMSZEREG", "DIMCONTINUE"),
    ("WYMWSPÓŁRZ", "DIMORDINATE"),
    ("WYMZMIEŃ", "DIMOVERRIDE"),
    ("WYMŁUK", "DIMARC"),
    ("WYMŚREDNICA", "DIMDIAMETER"),
    ("WYTNIJ", "CUTCLIP"),
    ("WYŚWIETLWW", "DCDISPLAY"),
    ("WŁAŚCIWOŚCI", "PROPERTIES"),
    ("ZAMKNIJ", "CLOSE"),
    ("ZAOKRĄGL", "FILLET"),
    ("ZAPISZ", "SAVE"),
    ("ZAPISZWSZYSTKO", "SAVEALL"),
    ("ZASŁONA", "WIPEOUT"),
    ("ZMCECHY", "CHPROP"),
    ("ZMIERZ", "MEASURE"),
    ("ZMIERZGEOM", "MEASUREGEOM"),
    ("ZMIEŃ", "CHPROP"),
    ("ZMSYS", "SETVAR"),
    ("ŁUK", "ARC"),
    ("ŚCIEŻKASZYK", "ARRAYPATH"),
];

/// The shortest abbreviation that resolves: two letters would shadow too much.
const MIN_PREFIX: usize = 3;

/// Upper case without the Polish letters (Ą → A, Ł → L…), so a name typed on
/// a keyboard without them still matches.
fn fold(name: &str) -> String {
    name.chars()
        .flat_map(char::to_uppercase)
        .map(|c| match c {
            'Ą' => 'A',
            'Ć' => 'C',
            'Ę' => 'E',
            'Ł' => 'L',
            'Ń' => 'N',
            'Ó' => 'O',
            'Ś' => 'S',
            'Ź' | 'Ż' => 'Z',
            c => c,
        })
        .collect()
}

/// The command a Polish name, or a Polish name shortened to a prefix only one
/// command shares, stands for. `None` for anything else.
pub fn command(typed: &str) -> Option<&'static str> {
    let typed = fold(typed);
    if let Some((_, command)) = NAMES.iter().find(|(name, _)| fold(name) == typed) {
        return Some(command);
    }
    if typed.chars().count() < MIN_PREFIX {
        return None;
    }
    let mut found = None;
    for (name, command) in NAMES {
        if !fold(name).starts_with(&typed) {
            continue;
        }
        match found {
            None => found = Some(*command),
            Some(earlier) if earlier == *command => {}
            Some(_) => return None,
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_names_with_and_without_polish_letters() {
        assert_eq!(command("LINIA"), Some("LINE"));
        assert_eq!(command("rozciągnij"), Some("STRETCH"));
        assert_eq!(command("ROZCIAGNIJ"), Some("STRETCH"));
        assert_eq!(command("ODSUŃ"), Some("OFFSET"));
        assert_eq!(command("-WARSTWA"), Some("-LAYER"));
    }

    #[test]
    fn a_prefix_resolves_only_when_one_command_starts_that_way() {
        assert_eq!(command("ROZC"), Some("STRETCH"));
        assert_eq!(command("ODS"), Some("OFFSET"));
        assert_eq!(command("RO"), None);
        let shared = NAMES
            .iter()
            .filter(|(name, _)| fold(name).starts_with("WYM"))
            .map(|(_, command)| *command)
            .collect::<std::collections::BTreeSet<_>>();
        assert!(shared.len() > 1);
        assert_eq!(command("WYM"), None);
        assert_eq!(command("XYZQ"), None);
    }

    #[test]
    fn the_table_is_sorted_and_each_name_is_spelled_once() {
        for pair in NAMES.windows(2) {
            assert!(
                pair[0].0 < pair[1].0,
                "{} is out of order or repeated",
                pair[1].0
            );
        }
        let folded: std::collections::HashSet<String> =
            NAMES.iter().map(|(name, _)| fold(name)).collect();
        assert_eq!(
            folded.len(),
            NAMES.len(),
            "two names fold to the same spelling"
        );
    }
}
