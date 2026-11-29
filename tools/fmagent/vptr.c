/*
 * vptr — click at an absolute position through a virtual pointer.
 *
 * The compositor's own pointer is shared with the person at the keyboard: moving it and pressing a
 * button through Hyprland's dispatchers races with their hand, and the click lands wherever their
 * mouse happens to be. A virtual pointer is a separate device, so the physical cursor never moves
 * and the two cannot interfere.
 *
 *   vptr <x> <y> <width> <height> [left|right|none]
 *
 * x and y are in the compositor's global layout space; width and height describe that layout.
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include <wayland-client.h>

#include "vptr-protocol.h"

#define BTN_LEFT 0x110
#define BTN_RIGHT 0x111

static struct zwlr_virtual_pointer_manager_v1 *manager;

static void on_global(void *data, struct wl_registry *registry, uint32_t name,
                      const char *interface, uint32_t version) {
    (void)data;
    if (strcmp(interface, zwlr_virtual_pointer_manager_v1_interface.name) == 0) {
        manager = wl_registry_bind(registry, name, &zwlr_virtual_pointer_manager_v1_interface,
                                   version < 2 ? version : 2);
    }
}

static void on_global_remove(void *data, struct wl_registry *registry, uint32_t name) {
    (void)data;
    (void)registry;
    (void)name;
}

static const struct wl_registry_listener listener = {on_global, on_global_remove};

static void pump(struct wl_display *display) {
    wl_display_roundtrip(display);
}

int main(int argc, char **argv) {
    if (argc < 5) {
        fprintf(stderr, "usage: %s <x> <y> <width> <height> [left|right|none]\n", argv[0]);
        return 64;
    }
    uint32_t x = (uint32_t)strtoul(argv[1], NULL, 10);
    uint32_t y = (uint32_t)strtoul(argv[2], NULL, 10);
    uint32_t width = (uint32_t)strtoul(argv[3], NULL, 10);
    uint32_t height = (uint32_t)strtoul(argv[4], NULL, 10);
    const char *button_name = argc > 5 ? argv[5] : "left";
    uint32_t button = strcmp(button_name, "right") == 0 ? BTN_RIGHT : BTN_LEFT;
    int click = strcmp(button_name, "none") != 0;

    struct wl_display *display = wl_display_connect(NULL);
    if (!display) {
        fprintf(stderr, "no wayland display\n");
        return 69;
    }
    struct wl_registry *registry = wl_display_get_registry(display);
    wl_registry_add_listener(registry, &listener, NULL);
    pump(display);
    if (!manager) {
        fprintf(stderr, "this compositor does not offer zwlr_virtual_pointer_manager_v1\n");
        wl_display_disconnect(display);
        return 70;
    }

    struct zwlr_virtual_pointer_v1 *pointer =
        zwlr_virtual_pointer_manager_v1_create_virtual_pointer(manager, NULL);
    if (!pointer) {
        fprintf(stderr, "could not create a virtual pointer\n");
        wl_display_disconnect(display);
        return 71;
    }

    uint32_t time = 0;
    zwlr_virtual_pointer_v1_motion_absolute(pointer, time, x, y, width, height);
    zwlr_virtual_pointer_v1_frame(pointer);
    pump(display);

    if (click) {
        zwlr_virtual_pointer_v1_button(pointer, time, button, 1);
        zwlr_virtual_pointer_v1_frame(pointer);
        pump(display);
        zwlr_virtual_pointer_v1_button(pointer, time, button, 0);
        zwlr_virtual_pointer_v1_frame(pointer);
        pump(display);
    }

    zwlr_virtual_pointer_v1_destroy(pointer);
    wl_display_disconnect(display);
    return 0;
}
