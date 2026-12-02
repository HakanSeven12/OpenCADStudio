// ============================================================================
// Sample DCL Test File for OpenCAD Studio One-Time DCL Translator
// ============================================================================
// Pair with sibling `test_dcl_import.lsp` (auto-discovered by the translator)
// to test:
//   - Custom prototype inheritance (`dim_box`)
//   - Standard layout containers (`boxed_column`, `row`, `boxed_radio_row`)
//   - Native API v37 controls (`slider`, `radio_button`, `list_box`,
//     `password_char`, `image`, `image_button`)
//   - Companion `.lsp` hints (numeric `edit_box` upgrade, `start_list` items,
//     `set_tile` defaults, `mode_tile`, `action_tile "accept"` validation,
//     and `(done_dialog 2)` hide-to-pick notice)
// ============================================================================

dim_box : edit_box {
  edit_width = 12;
}

beam_builder : dialog {
  label = "Beam &Generator (DCL Test)";

  : boxed_column {
    label = "Section Dimensions";
    : row {
      : dim_box { key = "eb_width";  label = "&Width (mm):";  value = "200"; }
      : dim_box { key = "eb_height"; label = "&Height (mm):"; value = "400"; }
    }
    : toggle { key = "chk_lock_h"; label = "&Lock height to 2x width"; value = "0"; }
    : slider {
      key = "sl_opacity";
      label = "Hatch Opacity (%)";
      min_value = 0;
      max_value = 100;
      small_increment = 5;
      big_increment = 20;
      value = "75";
    }
  }

  : boxed_radio_row {
    key = "rb_material";
    label = "Material";
    : radio_button { key = "r_steel";    label = "&Steel"; value = "1"; }
    : radio_button { key = "r_concrete"; label = "&Concrete"; }
    : radio_button { key = "r_timber";   label = "&Timber"; }
  }

  : boxed_column {
    label = "Layer && Classification";
    : popup_list {
      key = "cmb_grade";
      label = "Steel &Grade:";
      list = "S235\nS275\nS355";
      value = "2";
    }
    : list_box {
      key = "lb_layers";
      label = "Target &Layers (multi-select):";
      multiple_select = true;
      height = 5;
    }
    : edit_box {
      key = "eb_key";
      label = "Approval &PIN:";
      password_char = "*";
    }
  }

  : row {
    : image {
      key = "img_preview";
      width = 18;
      height = 5;
    }
    : image_button {
      key = "img_pick";
      label = "Pick Insertion Point";
      width = 10;
      height = 3;
    }
  }

  spacer_1;
  ok_cancel_help_errtile;
}
