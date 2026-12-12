// What the Rust part of Gestos offers the Swift app. See src/ffi.rs.
#include <stdbool.h>
#include <stdint.h>

void gestos_free(char *text);
void gestos_start(void (*changed)(void), void (*drawn)(const char *json));
void gestos_stop(void);
bool gestos_is_trusted(void);
void gestos_open_accessibility_settings(void);
bool gestos_permission_kept_for_another_build(void);
void gestos_reset_accessibility(void);
bool gestos_is_tiling(void);
void gestos_toggle_tiling(void);
void gestos_open_gestures_file(void);
void gestos_open_log(void);
char *gestos_settings(void);
char *gestos_save_settings(const char *json);
char *gestos_shortcut_text(uint16_t key_code, uint64_t flags);
void gestos_pause_shortcut(bool paused);
char *gestos_shortcut_label(const char *text);
void gestos_record_drawing(bool recording);
void gestos_set_apps(const char *json);
char *gestos_page(const char *json);
char *gestos_sidebar(void);
char *gestos_existing_gesture(const char *json);
char *gestos_offered_variables(bool for_typing);
bool gestos_gestures_running(void);
void gestos_set_gestures_running(bool running);
char *gestos_paused_apps(void);
char *gestos_set_paused(const char *app, bool paused);
void gestos_set_panels(void (*notice)(const char *json), void (*choose)(const char *json));
void gestos_chosen(int32_t index);
void gestos_read_app_shortcuts(const char *app, bool asked);
char *gestos_option_info(const char *json);
char *gestos_save_gesture(const char *json);
char *gestos_delete_gesture(const char *id);
char *gestos_restore_gesture(const char *id);
char *gestos_similar_gesture(const char *json);
char *gestos_steps(const char *text);
char *gestos_steps_text(const char *json);
char *gestos_import_preview(const char *path);
char *gestos_import_gestures(const char *path);
char *gestos_export_gestures(const char *path);
char *gestos_export_name(void);
char *gestos_remove_all_gestures(void);
char *gestos_report(void);
char *gestos_trackpad_conflicts(uint8_t fingers);
