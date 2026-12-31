//! The property groups of the class objects a drawing holds.

use document::objects::{
    ClassObjectData, ContextDataManager, DataLink, DataTable, DetailViewStyle, GeoData,
    GeoMapImage, GradientBackground, GroundPlaneBackground, IblBackground, ImageBackground,
    LightList, MentalRayRenderSettings, MotionPath, NavisworksModelDefinition,
    ObjectDataDescriptor, ObjectDataDictionary, PartialViewingIndex, PersistentSubentityManager,
    PointCloudColorMap, PointCloudDefinition, PointPath, RapidRtRenderSettings, RenderEntry,
    RenderEnvironment, RenderGlobal, RenderSettings, SectionManager, SectionSettings,
    SectionViewStyle, SpatialIndex, Sun, SunStudy, TvDeviceProperties, VbaProject, ViewRep,
    ViewRepModelSpaceSource, ViewRepModelSpaceViewSelectionSet, ViewRepOrientation,
    ViewRepSectionDefinition, ViewRepSourceManager, VisualLispData,
};

use super::{bounded_join, handle_text, preview_text, ro};
use crate::entities::object::PropSection;

/// The property group of a class object, `None` for one without data.
pub(super) fn class_object_section(data: &ClassObjectData) -> Option<PropSection> {
    let section = match data {
        ClassObjectData::Empty => return None,
        ClassObjectData::SpatialIndex(value) => spatial_index_section(value),
        ClassObjectData::ObjectDataDictionary(value) => object_data_dictionary_section(value),
        ClassObjectData::ObjectDataDescriptor(value) => object_data_descriptor_section(value),
        ClassObjectData::ObjectDataRecord(value) => PropSection {
            title: "Object Data Record".to_string(),
            props: vec![
                ro("Table", handle_text(value.table)),
                ro("Payload", format!("{} bytes", value.payload.len())),
            ],
        },
        ClassObjectData::VisualLispData(value) => visual_lisp_data_section(value),
        ClassObjectData::LayerFilter(value) => PropSection {
            title: "Layer Filter".to_string(),
            props: vec![ro("Names", bounded_join(value.names.iter().cloned(), 64))],
        },
        ClassObjectData::PartialViewingIndex(value) => partial_viewing_index_section(value),
        ClassObjectData::VbaProject(value) => vba_project_section(value),
        ClassObjectData::SectionManager(value) => section_manager_section(value),
        ClassObjectData::SectionSettings(value) => section_settings_section(value),
        ClassObjectData::GradientBackground(value) => gradient_background_section(value),
        ClassObjectData::GroundPlaneBackground(value) => ground_plane_background_section(value),
        ClassObjectData::IblBackground(value) => ibl_background_section(value),
        ClassObjectData::ImageBackground(value) => image_background_section(value),
        ClassObjectData::SkyLightBackground(value) => PropSection {
            title: "Sky Light Background".to_string(),
            props: vec![
                ro("Version", value.class_version.to_string()),
                ro("Sun", handle_text(value.sun)),
            ],
        },
        ClassObjectData::SolidBackground(value) => PropSection {
            title: "Solid Background".to_string(),
            props: vec![
                ro("Version", value.class_version.to_string()),
                ro("Color", format!("#{:06X}", value.color & 0x00FF_FFFF)),
            ],
        },
        ClassObjectData::RenderEntry(value) => render_entry_section(value),
        ClassObjectData::MotionPath(value) => motion_path_section(value),
        ClassObjectData::CurvePath(value) => PropSection {
            title: "Curve Path".to_string(),
            props: vec![
                ro("Version", value.class_version.to_string()),
                ro("Entity", handle_text(value.entity)),
            ],
        },
        ClassObjectData::PointPath(value) => point_path_section(value),
        ClassObjectData::TvDeviceProperties(value) => tv_device_properties_section(value),
        ClassObjectData::PointCloudDefinition(value)
        | ClassObjectData::PointCloudDefinitionEx(value) => point_cloud_definition_section(value),
        ClassObjectData::PointCloudDefinitionReactor(value)
        | ClassObjectData::PointCloudDefinitionReactorEx(value) => PropSection {
            title: "Point Cloud Reactor".to_string(),
            props: vec![ro("Version", value.class_version.to_string())],
        },
        ClassObjectData::PointCloudColorMap(value) => point_cloud_color_map_section(value),
        ClassObjectData::NavisworksModelDefinition(value) => navisworks_model_definition_section(value),
        ClassObjectData::ContextDataManager(value) => context_data_manager_section(value),
        ClassObjectData::SunStudy(value) => sun_study_section(value),
        ClassObjectData::DataTable(value) => data_table_section(value),
        ClassObjectData::DataLink(value) => data_link_section(value),
        ClassObjectData::PersistentSubentityManager(value) => persistent_subentity_manager_section(value),
        ClassObjectData::GeoMapImage(value) => geo_map_image_section(value),
        ClassObjectData::DetailViewStyle(value) => detail_view_style_section(value),
        ClassObjectData::SectionViewStyle(value) => section_view_style_section(value),
        ClassObjectData::AcMeCommandHistory(value) => PropSection {
            title: "Model Documentation Command History".to_string(),
            props: vec![ro("Version", value.class_version.to_string())],
        },
        ClassObjectData::AcMeScope(value) => PropSection {
            title: "Model Documentation Scope".to_string(),
            props: vec![ro("Version", value.class_version.to_string())],
        },
        ClassObjectData::AcMeStateManager(value) => PropSection {
            title: "Model Documentation State Manager".to_string(),
            props: vec![ro("Version", value.class_version.to_string())],
        },
        ClassObjectData::CsacDocumentOptions(value) => PropSection {
            title: "Model Documentation Options".to_string(),
            props: vec![ro("Version", value.class_version.to_string())],
        },
        ClassObjectData::ViewRepSourceManager(value) => view_rep_source_manager_section(value),
        ClassObjectData::ViewRepStandard(value) => PropSection {
            title: "View Representation Standard".to_string(),
            props: vec![ro("Values", format!("{:?}", value.values))],
        },
        ClassObjectData::ViewRepOrientationDefinition => PropSection {
            title: "View Representation Orientation Definition".to_string(),
            props: Vec::new(),
        },
        ClassObjectData::ViewRepOrientation(value) => view_rep_orientation_section(value),
        ClassObjectData::ViewRepSectionDefinition(value) => view_rep_section_definition_section(value),
        ClassObjectData::ViewRepModelSpaceViewSelectionSet(value) => view_rep_model_space_view_selection_set_section(value),
        ClassObjectData::ViewRep(value) => view_rep_section(value),
        ClassObjectData::ViewRepModelSpaceSource(value) => view_rep_model_space_source_section(value),
        ClassObjectData::LightList(list) => light_list_section(list),
        ClassObjectData::Sun(sun) => sun_section(sun),
        ClassObjectData::RenderSettings(settings) => render_settings_section(settings),
        ClassObjectData::MentalRayRenderSettings(settings) => mental_ray_render_settings_section(settings),
        ClassObjectData::RapidRtRenderSettings(settings) => rapid_rt_render_settings_section(settings),
        ClassObjectData::RenderEnvironment(environment) => render_environment_section(environment),
        ClassObjectData::RenderGlobal(global) => render_global_section(global),
    };
    Some(section)
}

/// The "Spatial Index" group.
fn spatial_index_section(value: &SpatialIndex) -> PropSection {
    PropSection {
        title: "Spatial Index".to_string(),
        props: vec![
            ro(
                "Updated",
                format!(
                    "Julian {}; {} ms",
                    value.last_updated_julian_day,
                    value.last_updated_milliseconds
                ),
            ),
            ro(
                "Extents",
                format!(
                    "{:.6},{:.6},{:.6} → {:.6},{:.6},{:.6}",
                    value.min_corner.x,
                    value.min_corner.y,
                    value.min_corner.z,
                    value.max_corner.x,
                    value.max_corner.y,
                    value.max_corner.z
                ),
            ),
            ro("Indexed Objects", value.indexed_objects.len().to_string()),
        ],
    }
}

/// The "Object Data Dictionary" group.
fn object_data_dictionary_section(value: &ObjectDataDictionary) -> PropSection {
    PropSection {
        title: "Object Data Dictionary".to_string(),
        props: vec![ro(
            "Entries",
            bounded_join(
                value
                    .entries
                    .iter()
                    .map(|(name, handle)| format!("{name}: {}", handle_text(*handle))),
                64,
            ),
        )],
    }
}

/// The "Object Data Descriptor" group.
fn object_data_descriptor_section(value: &ObjectDataDescriptor) -> PropSection {
    PropSection {
        title: "Object Data Descriptor".to_string(),
        props: vec![
            ro("Name", value.name.clone()),
            ro("Kind", value.kind.to_string()),
            ro("Payload", format!("{} bytes", value.payload.len())),
        ],
    }
}

/// The "AutoLISP Data" group.
fn visual_lisp_data_section(value: &VisualLispData) -> PropSection {
    use document::objects::VisualLispValue;
    PropSection {
        title: "AutoLISP Data".to_string(),
        props: vec![
            ro("Text", value.text.clone()),
            ro(
                "Values",
                bounded_join(
                    value.values.iter().map(|value| match value {
                        VisualLispValue::Real(real) => real.to_string(),
                        VisualLispValue::Object(handle) => handle_text(*handle),
                    }),
                    64,
                ),
            ),
        ],
    }
}

/// The "Partial Viewing Index" group.
fn partial_viewing_index_section(value: &PartialViewingIndex) -> PropSection {
    PropSection {
        title: "Partial Viewing Index".to_string(),
        props: vec![
            ro("Has Entries", value.has_entries.to_string()),
            ro(
                "Entries",
                bounded_join(
                    value.entries.iter().map(|entry| {
                        format!(
                            "{}: {:.4},{:.4},{:.4} → {:.4},{:.4},{:.4}",
                            handle_text(entry.object),
                            entry.extents_min.x,
                            entry.extents_min.y,
                            entry.extents_min.z,
                            entry.extents_max.x,
                            entry.extents_max.y,
                            entry.extents_max.z
                        )
                    }),
                    32,
                ),
            ),
        ],
    }
}

/// The "VBA Project" group.
fn vba_project_section(value: &VbaProject) -> PropSection {
    PropSection {
        title: "VBA Project".to_string(),
        props: vec![
            ro(
                "Detached Records",
                format!(
                    "{} leading / {} bytes; {} trailing / {} bytes",
                    value.storage.leading_records.len(),
                    value
                        .storage
                        .leading_records
                        .iter()
                        .map(|record| record.data.len())
                        .sum::<usize>(),
                    value.storage.trailing_records.len(),
                    value
                        .storage
                        .trailing_records
                        .iter()
                        .map(|record| record.data.len())
                        .sum::<usize>()
                ),
            ),
            ro(
                "Streams",
                value
                    .storage
                    .compound_file
                    .as_ref()
                    .map(|storage| storage.root.entries.len())
                    .unwrap_or_default()
                    .to_string(),
            ),
        ],
    }
}

/// The "Section Manager" group.
fn section_manager_section(value: &SectionManager) -> PropSection {
    PropSection {
        title: "Section Manager".to_string(),
        props: vec![
            ro("Live", value.is_live.to_string()),
            ro(
                "Sections",
                bounded_join(
                    value.sections.iter().map(|handle| handle_text(*handle)),
                    64,
                ),
            ),
        ],
    }
}

/// The "Section Settings" group.
fn section_settings_section(value: &SectionSettings) -> PropSection {
    PropSection {
        title: "Section Settings".to_string(),
        props: vec![
            ro("Current Type", value.current_type.to_string()),
            ro(
                "Types",
                bounded_join(
                    value.types.iter().map(|setting| {
                        let geometry = bounded_join(
                            setting.geometry.iter().map(|geometry| {
                                format!(
                                    "#{} flags {} layer '{}' linetype '{}' scale {:.4} weight {} transparency {}/{} hatch {} '{}' angle {:.4} spacing {:.4} scale {:.4} color {:?}",
                                    geometry.index,
                                    geometry.flags,
                                    geometry.layer,
                                    geometry.linetype,
                                    geometry.linetype_scale,
                                    geometry.lineweight,
                                    geometry.face_transparency,
                                    geometry.edge_transparency,
                                    geometry.hatch_type,
                                    geometry.hatch_pattern,
                                    geometry.hatch_angle,
                                    geometry.hatch_spacing,
                                    geometry.hatch_scale,
                                    geometry.color
                                )
                            }),
                            16,
                        );
                        format!(
                            "type {} generation {} sources [{}] destination {} file '{}' geometry {} [{}]",
                            setting.section_type,
                            setting.generation,
                            bounded_join(
                                setting.sources.iter().map(|handle| handle_text(*handle)),
                                32
                            ),
                            handle_text(setting.destination_block),
                            setting.destination_file,
                            setting.geometry.len(),
                            geometry
                        )
                    }),
                    16,
                ),
            ),
        ],
    }
}

/// The "Gradient Background" group.
fn gradient_background_section(value: &GradientBackground) -> PropSection {
    PropSection {
        title: "Gradient Background".to_string(),
        props: vec![
            ro("Version", value.class_version.to_string()),
            ro(
                "Colors",
                format!(
                    "#{:06X} / #{:06X} / #{:06X}",
                    value.color_top & 0x00FF_FFFF,
                    value.color_middle & 0x00FF_FFFF,
                    value.color_bottom & 0x00FF_FFFF
                ),
            ),
            ro(
                "Geometry",
                format!(
                    "horizon {:.6}; height {:.6}; rotation {:.6}",
                    value.horizon, value.height, value.rotation
                ),
            ),
        ],
    }
}

/// The "Ground Plane Background" group.
fn ground_plane_background_section(value: &GroundPlaneBackground) -> PropSection {
    PropSection {
        title: "Ground Plane Background".to_string(),
        props: vec![
            ro("Version", value.class_version.to_string()),
            ro(
                "Colors",
                format!(
                    "sky #{:06X}/#{:06X}; underground #{:06X}/#{:06X}; near/far #{:06X}/#{:06X}",
                    value.color_sky_zenith & 0x00FF_FFFF,
                    value.color_sky_horizon & 0x00FF_FFFF,
                    value.color_underground_horizon & 0x00FF_FFFF,
                    value.color_underground_azimuth & 0x00FF_FFFF,
                    value.color_near & 0x00FF_FFFF,
                    value.color_far & 0x00FF_FFFF
                ),
            ),
        ],
    }
}

/// The "Image Based Lighting Background" group.
fn ibl_background_section(value: &IblBackground) -> PropSection {
    PropSection {
        title: "Image Based Lighting Background".to_string(),
        props: vec![
            ro("Version", value.class_version.to_string()),
            ro("Enabled", value.enabled.to_string()),
            ro("Name", value.name.clone()),
            ro("Rotation", format!("{:.6}", value.rotation)),
            ro("Display Image", value.display_image.to_string()),
            ro(
                "Secondary Background",
                handle_text(value.secondary_background),
            ),
        ],
    }
}

/// The "Image Background" group.
fn image_background_section(value: &ImageBackground) -> PropSection {
    PropSection {
        title: "Image Background".to_string(),
        props: vec![
            ro("Version", value.class_version.to_string()),
            ro("File", value.filename.clone()),
            ro(
                "Display",
                format!(
                    "fit {}; aspect {}; tile {}",
                    value.fit_to_screen,
                    value.maintain_aspect_ratio,
                    value.use_tiling
                ),
            ),
            ro(
                "Offset / Scale",
                format!(
                    "{:.6},{:.6} / {:.6},{:.6}",
                    value.offset.x, value.offset.y, value.scale.x, value.scale.y
                ),
            ),
        ],
    }
}

/// The "Render History Entry" group.
fn render_entry_section(value: &RenderEntry) -> PropSection {
    PropSection {
        title: "Render History Entry".to_string(),
        props: vec![
            ro("Image", value.image_filename.clone()),
            ro(
                "Preset / View",
                format!("{} / {}", value.preset_name, value.view_name),
            ),
            ro("Size", format!("{}×{}", value.width, value.height)),
            ro(
                "Started",
                format!(
                    "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}",
                    value.start_year,
                    value.start_month,
                    value.start_day,
                    value.start_hour,
                    value.start_minute,
                    value.start_second,
                    value.start_millisecond
                ),
            ),
            ro(
                "Finished",
                format!(
                    "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}",
                    value.end_year,
                    value.end_month,
                    value.end_day,
                    value.end_hour,
                    value.end_minute,
                    value.end_second,
                    value.end_millisecond
                ),
            ),
            ro(
                "Statistics",
                format!(
                    "{:.4}s; {} memory; {} materials; {} lights; {} triangles; index {}",
                    value.render_time,
                    value.memory_amount,
                    value.material_count,
                    value.light_count,
                    value.triangle_count,
                    value.display_index
                ),
            ),
        ],
    }
}

/// The "Motion Path" group.
fn motion_path_section(value: &MotionPath) -> PropSection {
    PropSection {
        title: "Motion Path".to_string(),
        props: vec![
            ro("Version", value.class_version.to_string()),
            ro(
                "Camera / Target / View",
                format!(
                    "{} / {} / {}",
                    handle_text(value.camera_path),
                    handle_text(value.target_path),
                    handle_text(value.view)
                ),
            ),
            ro(
                "Playback",
                format!(
                    "{} frames at {} fps; corner deceleration {}",
                    value.frames, value.frame_rate, value.corner_deceleration
                ),
            ),
        ],
    }
}

/// The "Point Path" group.
fn point_path_section(value: &PointPath) -> PropSection {
    PropSection {
        title: "Point Path".to_string(),
        props: vec![
            ro("Version", value.class_version.to_string()),
            ro(
                "Point",
                format!("{:.8}, {:.8}, {:.8}", value.point.x, value.point.y, value.point.z),
            ),
        ],
    }
}

/// The "Graphics Device Properties" group.
fn tv_device_properties_section(value: &TvDeviceProperties) -> PropSection {
    PropSection {
        title: "Graphics Device Properties".to_string(),
        props: vec![
            ro("Flags", value.flags.to_string()),
            ro("Max Regen Threads", value.max_regen_threads.to_string()),
            ro(
                "Palette / Highlight",
                format!(
                    "{} / {} / {}",
                    value.use_lut_palette,
                    value.alternate_highlight,
                    value.alternate_highlight_color
                ),
            ),
            ro(
                "GPU",
                format!(
                    "geometry shader {}; blending {}; AA {:.4}; reserved {:.4}",
                    value.geometry_shader_usage,
                    value.blending_mode,
                    value.antialiasing_level,
                    value.reserved_double
                ),
            ),
        ],
    }
}

/// The "Point Cloud Definition" group.
fn point_cloud_definition_section(value: &PointCloudDefinition) -> PropSection {
    PropSection {
        title: "Point Cloud Definition".to_string(),
        props: vec![
            ro("Version", value.class_version.to_string()),
            ro("File", value.source_filename.clone()),
            ro("Loaded", value.is_loaded.to_string()),
            ro("Points", value.point_count.to_string()),
            ro(
                "Extents",
                format!(
                    "{:.6},{:.6},{:.6} → {:.6},{:.6},{:.6}",
                    value.extents_min.x,
                    value.extents_min.y,
                    value.extents_min.z,
                    value.extents_max.x,
                    value.extents_max.y,
                    value.extents_max.z
                ),
            ),
        ],
    }
}

/// The "Point Cloud Color Map" group.
fn point_cloud_color_map_section(value: &PointCloudColorMap) -> PropSection {
    PropSection {
        title: "Point Cloud Color Map".to_string(),
        props: vec![
            ro("Version", value.class_version.to_string()),
            ro(
                "Defaults",
                format!(
                    "intensity '{}'; elevation '{}'; classification '{}'",
                    value.default_intensity_scheme,
                    value.default_elevation_scheme,
                    value.default_classification_scheme
                ),
            ),
            ro(
                "Ramps",
                bounded_join(
                    value.color_ramps.iter().map(|ramp| {
                        format!("{} v{} ({} colours)", ramp.name, ramp.class_version, ramp.colors.len())
                    }),
                    32,
                ),
            ),
            ro(
                "Classification Ramps",
                bounded_join(
                    value.classification_color_ramps.iter().map(|ramp| {
                        format!("{} v{} ({} colours)", ramp.name, ramp.class_version, ramp.colors.len())
                    }),
                    32,
                ),
            ),
        ],
    }
}

/// The "Coordination Model Definition" group.
fn navisworks_model_definition_section(value: &NavisworksModelDefinition) -> PropSection {
    PropSection {
        title: "Coordination Model Definition".to_string(),
        props: vec![
            ro("Path", value.path.clone()),
            ro(
                "State",
                format!(
                    "flags {}; status {}; host visible {}",
                    value.flags, value.status, value.host_drawing_visibility
                ),
            ),
            ro(
                "Extents",
                format!(
                    "{:.6},{:.6},{:.6} → {:.6},{:.6},{:.6}",
                    value.extents_min.x,
                    value.extents_min.y,
                    value.extents_min.z,
                    value.extents_max.x,
                    value.extents_max.y,
                    value.extents_max.z
                ),
            ),
        ],
    }
}

/// The "Context Data Manager" group.
fn context_data_manager_section(value: &ContextDataManager) -> PropSection {
    PropSection {
        title: "Context Data Manager".to_string(),
        props: vec![
            ro("Object Context", handle_text(value.object_context)),
            ro(
                "Sub-Managers",
                bounded_join(
                    value.sub_managers.iter().map(|manager| {
                        format!(
                            "{} [{}]",
                            handle_text(manager.handle),
                            bounded_join(
                                manager.entries.iter().map(|entry| format!(
                                    "{}={}",
                                    entry.name,
                                    handle_text(entry.item)
                                )),
                                32
                            )
                        )
                    }),
                    32,
                ),
            ),
        ],
    }
}

/// The "Sun Study" group.
fn sun_study_section(value: &SunStudy) -> PropSection {
    PropSection {
        title: "Sun Study".to_string(),
        props: vec![
            ro("Name", value.setup_name.clone()),
            ro("Description", value.description.clone()),
            ro(
                "Output",
                format!(
                    "type {}; subset {} '{} / {}'; calendar {}; range {}",
                    value.output_type,
                    value.use_subset,
                    value.sheet_set_name,
                    value.sheet_subset_name,
                    value.select_dates_from_calendar,
                    value.select_range_of_dates
                ),
            ),
            ro(
                "Dates",
                bounded_join(
                    value.dates.iter().map(|date| {
                        format!("Julian {} @ {} ms", date.julian_day, date.milliseconds)
                    }),
                    64,
                ),
            ),
            ro(
                "Time",
                format!(
                    "{}..{} every {}; active hours {}",
                    value.start_time,
                    value.end_time,
                    value.interval,
                    value.hours.iter().filter(|enabled| **enabled).count()
                ),
            ),
            ro(
                "Layout",
                format!(
                    "shade {}; viewports {}; {}×{} spacing {:.6}; lock {}; labels {}",
                    value.shade_plot_type,
                    value.viewport_count,
                    value.rows,
                    value.columns,
                    value.spacing,
                    value.lock_viewports,
                    value.label_viewports
                ),
            ),
            ro(
                "References",
                format!(
                    "wizard {}; view {}; visual style {}; text style {}",
                    handle_text(value.page_setup_wizard),
                    handle_text(value.view),
                    handle_text(value.visual_style),
                    handle_text(value.text_style)
                ),
            ),
        ],
    }
}

/// The "Data Table" group.
fn data_table_section(value: &DataTable) -> PropSection {
    PropSection {
        title: format!("Data Table · {}", value.name),
        props: vec![
            ro(
                "Shape",
                format!(
                    "{} rows; {} columns; flags {}",
                    value.row_count,
                    value.columns.len(),
                    value.flags
                ),
            ),
            ro(
                "Columns",
                bounded_join(
                    value.columns.iter().map(|column| {
                        format!(
                            "{} type {} rows [{}]",
                            column.name,
                            column.value_type,
                            bounded_join(
                                column.rows.iter().map(|cell| format!(
                                    "{} | {:.8} | {}",
                                    cell.integer,
                                    cell.real,
                                    preview_text(&cell.text, 128)
                                )),
                                32
                            )
                        )
                    }),
                    32,
                ),
            ),
        ],
    }
}

/// The "Data Link" group.
fn data_link_section(value: &DataLink) -> PropSection {
    PropSection {
        title: "Data Link".to_string(),
        props: vec![
            ro("Adapter", value.data_adapter.clone()),
            ro("Description", value.description.clone()),
            ro("Tooltip", value.tooltip.clone()),
            ro(
                "Connection",
                preview_text(&value.connection_string, 1024),
            ),
            ro(
                "Options",
                format!(
                    "{} / update {}; flags {}; path {}; status {} '{}'",
                    value.option,
                    value.update_option,
                    value.flags,
                    value.path_option,
                    value.status_flags,
                    value.update_status
                ),
            ),
            ro(
                "Updated",
                format!(
                    "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}",
                    value.year,
                    value.month,
                    value.day,
                    value.hour,
                    value.minute,
                    value.second,
                    value.millisecond
                ),
            ),
            ro("Owner", handle_text(value.hard_owner)),
            ro(
                "Custom Data",
                bounded_join(
                    value.custom_data.iter().map(|entry| {
                        format!(
                            "{}='{}'",
                            handle_text(entry.target),
                            preview_text(&entry.value, 256)
                        )
                    }),
                    64,
                ),
            ),
        ],
    }
}

/// The "Persistent Subentity Manager" group.
fn persistent_subentity_manager_section(value: &PersistentSubentityManager) -> PropSection {
    PropSection {
        title: "Persistent Subentity Manager".to_string(),
        props: vec![
            ro("Version", value.class_version.to_string()),
            ro(
                "Reserved",
                format!("{}/{}", value.reserved_zero, value.reserved_two),
            ),
            ro(
                "Steps",
                format!(
                    "{} declared; [{}]",
                    value.associated_step_count,
                    bounded_join(value.steps.iter().map(ToString::to_string), 128)
                ),
            ),
            ro(
                "Subentities",
                format!(
                    "{} declared; [{}]",
                    value.associated_subentity_count,
                    bounded_join(value.subentities.iter().map(ToString::to_string), 128)
                ),
            ),
        ],
    }
}

/// The "Geographic Map Image" group.
fn geo_map_image_section(value: &GeoMapImage) -> PropSection {
    PropSection {
        title: "Geographic Map Image".to_string(),
        props: vec![
            ro("Version", value.class_version.to_string()),
            ro(
                "Origin / Size",
                format!(
                    "{:.8},{:.8},{:.8} / {:.4}×{:.4}",
                    value.origin.x,
                    value.origin.y,
                    value.origin.z,
                    value.image_size.x,
                    value.image_size.y
                ),
            ),
            ro(
                "Display",
                format!(
                    "properties {}; clip {}; brightness {}; contrast {}; fade {}",
                    value.display_properties,
                    value.clipping_enabled,
                    value.brightness,
                    value.contrast,
                    value.fade
                ),
            ),
        ],
    }
}

/// The "Detail View Style" group.
fn detail_view_style_section(value: &DetailViewStyle) -> PropSection {
    PropSection {
        title: format!("Detail View Style · {}", value.base.display_name),
        props: vec![
            ro("Description", value.base.description.clone()),
            ro(
                "State",
                format!(
                    "base v{} flags {}; modified {}; v{} flags {}",
                    value.base.class_version,
                    value.base.flags,
                    value.base.modified_for_recompute,
                    value.class_version,
                    value.flags
                ),
            ),
            ro(
                "Identifier",
                format!(
                    "style {}; color {:?}; height {:.6}; excluded '{}'; offset {:.6}; placement {}",
                    handle_text(value.identifier_style),
                    value.identifier_color,
                    value.identifier_height,
                    value.identifier_excluded_characters,
                    value.identifier_offset,
                    value.identifier_placement
                ),
            ),
            ro(
                "Arrow / Boundary",
                format!(
                    "symbol {} color {:?} size {:.6}; boundary {} weight {} color {:?}",
                    handle_text(value.arrow_symbol),
                    value.arrow_symbol_color,
                    value.arrow_symbol_size,
                    handle_text(value.boundary_linetype),
                    value.boundary_lineweight,
                    value.boundary_color
                ),
            ),
            ro(
                "View Label",
                format!(
                    "style {} color {:?} height {:.6}; attachment {}; offset {:.6}; alignment {}; pattern '{}'",
                    handle_text(value.view_label_text_style),
                    value.view_label_text_color,
                    value.view_label_text_height,
                    value.view_label_attachment,
                    value.view_label_offset,
                    value.view_label_alignment,
                    value.view_label_pattern
                ),
            ),
            ro(
                "Connection / Border",
                format!(
                    "{} weight {} color {:?}; {} weight {} color {:?}; model edge {}",
                    handle_text(value.connection_linetype),
                    value.connection_lineweight,
                    value.connection_color,
                    handle_text(value.border_linetype),
                    value.border_lineweight,
                    value.border_color,
                    value.model_edge
                ),
            ),
        ],
    }
}

/// The "Section View Style" group.
fn section_view_style_section(value: &SectionViewStyle) -> PropSection {
    PropSection {
        title: format!("Section View Style · {}", value.base.display_name),
        props: vec![
            ro("Description", value.base.description.clone()),
            ro(
                "State",
                format!(
                    "base v{} flags {}; modified {}; v{} flags {}; reserved {:?}",
                    value.base.class_version,
                    value.base.flags,
                    value.base.modified_for_recompute,
                    value.class_version,
                    value.flags,
                    value.reserved_flags
                ),
            ),
            ro(
                "Identifier / Arrows",
                format!(
                    "style {} color {:?} height {:.6}; symbols {}/{} color {:?} size {:.6}; excluded '{}'; extension {:.6}",
                    handle_text(value.identifier_style),
                    value.identifier_color,
                    value.identifier_height,
                    handle_text(value.arrow_start_symbol),
                    handle_text(value.arrow_end_symbol),
                    value.arrow_symbol_color,
                    value.arrow_symbol_size,
                    value.identifier_excluded_characters,
                    value.arrow_symbol_extension_length
                ),
            ),
            ro(
                "Plane / Bend",
                format!(
                    "plane {} weight {} color {:?}; bend {} weight {} color {:?}; lengths {:.6}/{:.6}",
                    handle_text(value.plane_linetype),
                    value.plane_lineweight,
                    value.plane_color,
                    handle_text(value.bend_linetype),
                    value.bend_lineweight,
                    value.bend_color,
                    value.bend_line_length,
                    value.end_line_length
                ),
            ),
            ro(
                "View Label",
                format!(
                    "style {} color {:?} height {:.6}; attachment {}; offset {:.6}; alignment {}; pattern '{}'",
                    handle_text(value.view_label_text_style),
                    value.view_label_text_color,
                    value.view_label_text_height,
                    value.view_label_attachment,
                    value.view_label_offset,
                    value.view_label_alignment,
                    value.view_label_pattern
                ),
            ),
            ro(
                "Hatch",
                format!(
                    "color {:?}; background {:?}; pattern '{}'; scale {:.6}; transparency {}; angles [{}]",
                    value.hatch_color,
                    value.hatch_background_color,
                    value.hatch_pattern,
                    value.hatch_scale,
                    value.hatch_transparency,
                    bounded_join(value.hatch_angles.iter().map(|angle| format!("{angle:.6}")), 64)
                ),
            ),
            ro(
                "Placement",
                format!(
                    "identifier {} offset {:.6}; arrow {}; overshoot {:.6}",
                    value.identifier_position,
                    value.identifier_offset,
                    value.arrow_position,
                    value.end_line_overshoot
                ),
            ),
        ],
    }
}

/// The "View Representation Source Manager" group.
fn view_rep_source_manager_section(value: &ViewRepSourceManager) -> PropSection {
    PropSection {
        title: "View Representation Source Manager".to_string(),
        props: vec![
            ro("Has Source", value.has_source.to_string()),
            ro("Source", handle_text(value.source)),
            ro("Status", value.status.to_string()),
        ],
    }
}

/// The "View Representation Orientation" group.
fn view_rep_orientation_section(value: &ViewRepOrientation) -> PropSection {
    PropSection {
        title: "View Representation Orientation".to_string(),
        props: vec![
            ro(
                "Camera",
                format!("{:.8},{:.8},{:.8}", value.camera.x, value.camera.y, value.camera.z),
            ),
            ro(
                "Target",
                format!("{:.8},{:.8},{:.8}", value.target.x, value.target.y, value.target.z),
            ),
            ro(
                "Normal",
                format!("{:.8},{:.8},{:.8}", value.normal.x, value.normal.y, value.normal.z),
            ),
        ],
    }
}

/// The "View Representation Section Definition" group.
fn view_rep_section_definition_section(value: &ViewRepSectionDefinition) -> PropSection {
    PropSection {
        title: "View Representation Section Definition".to_string(),
        props: vec![
            ro("Version", value.version.to_string()),
            ro("Depth", format!("{:.8}", value.section_depth)),
            ro("Flags", format!("{:?}", value.flags)),
        ],
    }
}

/// The "View Representation Selection Set" group.
fn view_rep_model_space_view_selection_set_section(value: &ViewRepModelSpaceViewSelectionSet) -> PropSection {
    PropSection {
        title: "View Representation Selection Set".to_string(),
        props: vec![
            ro("Version", value.version.to_string()),
            ro(
                "Entities",
                bounded_join(
                    value.entities.iter().map(|handle| handle_text(*handle)),
                    128,
                ),
            ),
        ],
    }
}

/// The "View Representation" group.
fn view_rep_section(value: &ViewRep) -> PropSection {
    PropSection {
        title: format!("View Representation · {}", value.name),
        props: vec![
            ro(
                "Header",
                format!(
                    "{:?}; scale {}; status {}; description '{}'",
                    value.header_values, value.scale, value.header_status, value.description
                ),
            ),
            ro(
                "Source",
                format!(
                    "id {}; enabled {}; version {}; model {}; guid {:08X}-{:04X}-{:04X}-{:?}",
                    value.source_id,
                    value.source_enabled,
                    value.source_version,
                    value.model_id,
                    value.guid.data1,
                    value.guid.data2,
                    value.guid.data3,
                    value.guid.data4
                ),
            ),
            ro(
                "Geometry",
                format!(
                    "marker {}; transform v{} {:?}; database {}; geometry v{} marker {}; sketches {}",
                    value.marker,
                    value.transform_version,
                    value.transform,
                    value.database_id,
                    value.geometry_version,
                    value.geometry_marker,
                    value.sketches.len()
                ),
            ),
            ro(
                "References",
                format!(
                    "related {:?}; source manager {}; owned {:?}; optional {:?}; orientation {}; linked {:?}; style {}",
                    value.related_objects.map(handle_text),
                    handle_text(value.source_manager),
                    value.owned_objects.map(handle_text),
                    value.optional_objects.map(handle_text),
                    handle_text(value.orientation),
                    value.linked_views.map(handle_text),
                    handle_text(value.style)
                ),
            ),
            ro(
                "Placement",
                format!(
                    "{:.8},{:.8}; rotation {:.8}; active {}; projection {}",
                    value.position.x,
                    value.position.y,
                    value.rotation,
                    value.is_active,
                    value.projection
                ),
            ),
            ro(
                "Actions / Parent",
                format!(
                    "mode {}; action {}; has parent {}; parent {}; section paths {}",
                    value.action_mode,
                    value.action.map(handle_text).unwrap_or_else(|| "None".to_string()),
                    value.has_parent,
                    handle_text(value.parent),
                    value.section_sketches.len()
                ),
            ),
            ro(
                "Tail / Block Path",
                format!(
                    "version {}; state {}; id {}; path count {}; version {}; id {}; enabled {}; entries {}",
                    value.tail_version,
                    value.tail_state,
                    value.tail_id,
                    value.path_count,
                    value.path_version,
                    value.path_id,
                    value.has_block_path,
                    value.block_path.as_ref().map(|path| path.entries.len()).unwrap_or_default()
                ),
            ),
        ],
    }
}

/// The "View Representation Model Source" group.
fn view_rep_model_space_source_section(value: &ViewRepModelSpaceSource) -> PropSection {
    PropSection {
        title: "View Representation Model Source".to_string(),
        props: vec![
            ro(
                "Header",
                format!(
                    "enabled {}; values {:?}; source v{} status {}; tail {:?}",
                    value.enabled,
                    value.header_values,
                    value.source_version,
                    value.source_status,
                    value.tail_values
                ),
            ),
            ro("Transform", format!("{:?}", value.transform)),
            ro(
                "References",
                format!(
                    "model {}; references {:?}; orientation {}",
                    handle_text(value.model),
                    value.references.map(handle_text),
                    handle_text(value.orientation)
                ),
            ),
            ro(
                "GUID",
                format!(
                    "{:08X}-{:04X}-{:04X}-{:?}",
                    value.guid.data1,
                    value.guid.data2,
                    value.guid.data3,
                    value.guid.data4
                ),
            ),
        ],
    }
}

/// The "Light List" group.
fn light_list_section(list: &LightList) -> PropSection {
    PropSection {
        title: "Light List".to_string(),
        props: vec![
            ro("Version", list.class_version.to_string()),
            ro("Lights", list.lights.len().to_string()),
            ro(
                "Entries",
                bounded_join(
                    list.lights.iter().map(|light| {
                        format!("{}={}", light.name, handle_text(light.handle))
                    }),
                    64,
                ),
            ),
        ],
    }
}

/// The "Sun" group.
fn sun_section(sun: &Sun) -> PropSection {
    PropSection {
        title: "Sun".to_string(),
        props: vec![
            ro("Version", sun.class_version.to_string()),
            ro("On", sun.is_on.to_string()),
            ro("Color", format!("{:?}", sun.color)),
            ro("Intensity", format!("{:.6}", sun.intensity)),
            ro(
                "Date / Time",
                format!(
                    "Julian {}; {} ms; DST {}",
                    sun.julian_day, sun.milliseconds, sun.is_daylight_savings_on
                ),
            ),
            ro(
                "Shadows",
                format!(
                    "enabled {}; type {}; map {}; softness {}",
                    sun.has_shadow,
                    sun.shadow_type,
                    sun.shadow_map_size,
                    sun.shadow_softness
                ),
            ),
        ],
    }
}

/// The "Render Settings" group.
fn render_settings_section(settings: &RenderSettings) -> PropSection {
    PropSection {
        title: "Render Settings".to_string(),
        props: vec![
            ro("Version", settings.class_version.to_string()),
            ro("Name", settings.name.clone()),
            ro("Description", settings.description.clone()),
            ro(
                "Flags",
                format!(
                    "fog {}; fog background {}; backfaces {}; environment {}",
                    settings.fog_enabled,
                    settings.fog_background_enabled,
                    settings.backfaces_enabled,
                    settings.environment_image_enabled
                ),
            ),
            ro(
                "Environment Image",
                settings.environment_image_filename.clone(),
            ),
            ro(
                "Display",
                format!(
                    "index {}; predefined {}",
                    settings.display_index, settings.has_predefined
                ),
            ),
        ],
    }
}

/// The "Mental Ray" group.
fn mental_ray_render_settings_section(settings: &MentalRayRenderSettings) -> PropSection {
    PropSection {
        title: "Mental Ray".to_string(),
        props: vec![
            ro("Preset", settings.base.name.clone()),
            ro(
                "Version",
                format!(
                    "base {}; mental ray {}",
                    settings.base.class_version, settings.version
                ),
            ),
            ro(
                "Preset State",
                format!(
                    "description '{}'; display {}; predefined {}; fog {}/{}; backfaces {}; environment {} '{}'",
                    settings.base.description,
                    settings.base.display_index,
                    settings.base.has_predefined,
                    settings.base.fog_enabled,
                    settings.base.fog_background_enabled,
                    settings.base.backfaces_enabled,
                    settings.base.environment_image_enabled,
                    settings.base.environment_image_filename
                ),
            ),
            ro(
                "Sampling",
                format!(
                    "{}..{}; filter {} {:.4}×{:.4}; contrast {:?}",
                    settings.sampling_min,
                    settings.sampling_max,
                    settings.sampling_filter,
                    settings.sampling_filter_width,
                    settings.sampling_filter_height,
                    settings.sampling_contrast
                ),
            ),
            ro(
                "Ray Tracing",
                format!(
                    "{}; depth {:?}; shadows {} / maps {}",
                    settings.ray_tracing_enabled,
                    settings.ray_trace_depth,
                    settings.shadow_mode,
                    settings.shadow_maps_enabled
                ),
            ),
            ro(
                "Global Illumination",
                format!(
                    "{}; samples {}; radius {} {:.6}; photons {}; trace {:?}",
                    settings.global_illumination_enabled,
                    settings.global_illumination_sample_count,
                    settings.global_illumination_sample_radius_enabled,
                    settings.global_illumination_sample_radius,
                    settings.photons_per_light,
                    settings.photon_trace_depth
                ),
            ),
            ro(
                "Final Gather",
                format!(
                    "{}; rays {}; state {:?}; radius {:?}",
                    settings.final_gathering_enabled,
                    settings.final_gathering_ray_count,
                    settings.final_gathering_sample_radius_state,
                    settings.final_gathering_sample_radius
                ),
            ),
            ro(
                "Diagnostics",
                format!(
                    "mode {}; grid {} size {:.6}; photon {}; BSP {}; samples {}; luminance {:.6}",
                    settings.diagnostics_mode,
                    settings.diagnostics_grid_mode,
                    settings.diagnostics_grid_size,
                    settings.diagnostics_photon_mode,
                    settings.diagnostics_bsp_mode,
                    settings.diagnostics_samples_mode,
                    settings.light_luminance_scale
                ),
            ),
            ro(
                "Execution",
                format!(
                    "export {}; description '{}'; tile {} order {}; memory {}; energy {:.6}",
                    settings.export_mi_enabled,
                    settings.description,
                    settings.tile_size,
                    settings.tile_order,
                    settings.memory_limit,
                    settings.energy_multiplier
                ),
            ),
        ],
    }
}

/// The "Rapid RT" group.
fn rapid_rt_render_settings_section(settings: &RapidRtRenderSettings) -> PropSection {
    PropSection {
        title: "Rapid RT".to_string(),
        props: vec![
            ro("Preset", settings.base.name.clone()),
            ro(
                "Version",
                format!(
                    "base {}; Rapid RT {}",
                    settings.base.class_version, settings.version
                ),
            ),
            ro(
                "Preset State",
                format!(
                    "description '{}'; display {}; predefined {}; fog {}/{}; backfaces {}; environment {} '{}'",
                    settings.base.description,
                    settings.base.display_index,
                    settings.base.has_predefined,
                    settings.base.fog_enabled,
                    settings.base.fog_background_enabled,
                    settings.base.backfaces_enabled,
                    settings.base.environment_image_enabled,
                    settings.base.environment_image_filename
                ),
            ),
            ro(
                "Target / Level / Time",
                format!(
                    "{} / {} / {}",
                    settings.render_target,
                    settings.render_level,
                    settings.render_time
                ),
            ),
            ro(
                "Lighting / Filter",
                format!(
                    "{} / {} {:.4}×{:.4}",
                    settings.lighting_model,
                    settings.filter_type,
                    settings.filter_width,
                    settings.filter_height
                ),
            ),
        ],
    }
}

/// The "Render Environment" group.
fn render_environment_section(environment: &RenderEnvironment) -> PropSection {
    PropSection {
        title: "Render Environment".to_string(),
        props: vec![
            ro("Version", environment.class_version.to_string()),
            ro(
                "Fog",
                format!(
                    "{}; background {}; color {:?}; density {:.4}..{:.4}; distance {:.4}..{:.4}",
                    environment.fog_enabled,
                    environment.fog_background_enabled,
                    environment.fog_color,
                    environment.fog_density_near,
                    environment.fog_density_far,
                    environment.fog_distance_near,
                    environment.fog_distance_far
                ),
            ),
            ro(
                "Environment Image",
                format!(
                    "{} · {}",
                    environment.environment_image_enabled,
                    environment.environment_image_filename
                ),
            ),
        ],
    }
}

/// The "Render Output" group.
fn render_global_section(global: &RenderGlobal) -> PropSection {
    PropSection {
        title: "Render Output".to_string(),
        props: vec![
            ro("Version", global.class_version.to_string()),
            ro(
                "Procedure / Destination",
                format!("{} / {}", global.procedure, global.destination),
            ),
            ro(
                "Image",
                format!(
                    "{}×{}; save {} · {}",
                    global.image_width,
                    global.image_height,
                    global.save_enabled,
                    global.save_filename
                ),
            ),
            ro(
                "Display",
                format!(
                    "predefined first {}; high-level info {}",
                    global.predefined_presets_first, global.high_level_info
                ),
            ),
        ],
    }
}

/// The "Geographic Location" group.
pub(super) fn geo_data_section(value: &GeoData) -> PropSection {
    PropSection {
        title: "Geographic Location".to_string(),
        props: vec![
            ro("Version", value.version.to_string()),
            ro("Coordinate Type", value.coordinate_type.to_string()),
            ro(
                "Design Point",
                format!(
                    "{:.8}, {:.8}, {:.8}",
                    value.design_point.x, value.design_point.y, value.design_point.z
                ),
            ),
            ro(
                "Reference Point",
                format!(
                    "{:.8}, {:.8}, {:.8}",
                    value.reference_point.x,
                    value.reference_point.y,
                    value.reference_point.z
                ),
            ),
            ro(
                "North",
                format!(
                    "{:.8}, {:.8}",
                    value.north_direction.x, value.north_direction.y
                ),
            ),
            ro(
                "Up",
                format!(
                    "{:.8}, {:.8}, {:.8}",
                    value.up_direction.x, value.up_direction.y, value.up_direction.z
                ),
            ),
            ro(
                "Units / Scale",
                format!(
                    "horizontal {} × {:.12}; vertical {} × {:.12}; user {:.12}",
                    value.horizontal_units,
                    value.horizontal_unit_scale,
                    value.vertical_units,
                    value.vertical_unit_scale,
                    value.user_scale_factor
                ),
            ),
            ro(
                "Sea Level",
                format!(
                    "enabled {}; elevation {:.8}; radius {:.8}",
                    value.sea_level_correction,
                    value.sea_level_elevation,
                    value.coordinate_projection_radius
                ),
            ),
            ro(
                "Coordinate System",
                preview_text(&value.coordinate_system_definition, 1024),
            ),
            ro("Datum", preview_text(&value.coordinate_system_datum, 512)),
            ro("WKT", preview_text(&value.coordinate_system_wkt, 1024)),
            ro(
                "Transformation Mesh",
                format!(
                    "{} points; {} faces",
                    value.mesh_points.len(),
                    value.mesh_faces.len()
                ),
            ),
            ro(
                "Observation",
                format!(
                    "{} → {}; coverage {}; RSS {}",
                    value.observation_from_tag,
                    value.observation_to_tag,
                    value.observation_coverage_tag,
                    value.geo_rss_tag
                ),
            ),
        ],
    }
}
