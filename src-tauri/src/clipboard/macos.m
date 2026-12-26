#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

void wt_set_application_icon(const uint8_t *bytes, size_t length) {
    @autoreleasepool {
        // 打包后的 .app 已通过 Info.plist 的 CFBundleIconFile 加载内置 icon.icns，避免重复解码驻留。
        if ([NSBundle.mainBundle objectForInfoDictionaryKey:@"CFBundleIconFile"] != nil) {
            return;
        }
        NSData *data = [NSData dataWithBytes:bytes length:length];
        NSImage *image = [[NSImage alloc] initWithData:data];
        if (!image) return;
        void (^setIcon)(void) = ^{
            NSApp.applicationIconImage = image;
        };
        if (NSThread.isMainThread) setIcon();
        else dispatch_sync(dispatch_get_main_queue(), setIcon);
    }
}

typedef struct {
    pid_t pid;
    AXUIElementRef window;
} WTTarget;

static pid_t g_last_external_pid = 0;
static AXUIElementRef g_last_external_window = NULL;
static NSTimeInterval g_last_external_uptime = 0;

static AXUIElementRef focused_window(pid_t pid) {
    AXUIElementRef application = AXUIElementCreateApplication(pid);
    if (!application) return NULL;
    CFTypeRef window = NULL;
    if (AXUIElementCopyAttributeValue(application, kAXFocusedWindowAttribute, &window) != kAXErrorSuccess || !window) {
        if (window) {
            CFRelease(window);
            window = NULL;
        }
        AXUIElementCopyAttributeValue(application, kAXMainWindowAttribute, &window);
    }
    CFRelease(application);
    return (AXUIElementRef)window;
}

static BOOL is_ignored_app(NSRunningApplication *app) {
    if (!app || app.terminated) return YES;
    pid_t pid = app.processIdentifier;
    if (pid <= 0 || pid == getpid()) return YES;
    NSString *bundle = app.bundleIdentifier;
    if (!bundle) return NO;
    return [bundle isEqualToString:@"com.apple.UserNotificationCenter"]
        || [bundle isEqualToString:@"com.apple.SecurityAgent"]
        || [bundle isEqualToString:@"com.apple.controlcenter"]
        || [bundle isEqualToString:@"com.apple.notificationcenterui"];
}

static void record_external_app(NSRunningApplication *app) {
    if (is_ignored_app(app)) return;
    g_last_external_pid = app.processIdentifier;
    g_last_external_uptime = NSProcessInfo.processInfo.systemUptime;
    if (g_last_external_window) {
        CFRelease(g_last_external_window);
        g_last_external_window = NULL;
    }
    if (AXIsProcessTrusted()) {
        g_last_external_window = focused_window(g_last_external_pid);
    }
}

void wt_clip_init_observer(void) {
    static dispatch_once_t onceToken;
    dispatch_once(&onceToken, ^{
        void (^setup)(void) = ^{
            record_external_app(NSWorkspace.sharedWorkspace.frontmostApplication);
            NSNotificationCenter *center = NSWorkspace.sharedWorkspace.notificationCenter;
            [center addObserverForName:NSWorkspaceDidActivateApplicationNotification
                                object:nil
                                 queue:[NSOperationQueue mainQueue]
                            usingBlock:^(NSNotification *note) {
                record_external_app(note.userInfo[NSWorkspaceApplicationKey]);
            }];
            [center addObserverForName:NSWorkspaceDidDeactivateApplicationNotification
                                object:nil
                                 queue:[NSOperationQueue mainQueue]
                            usingBlock:^(NSNotification *note) {
                record_external_app(note.userInfo[NSWorkspaceApplicationKey]);
            }];
        };
        if (NSThread.isMainThread) setup();
        else dispatch_sync(dispatch_get_main_queue(), setup);
    });
}

int64_t wt_clip_sequence(void) {
    @autoreleasepool { return NSPasteboard.generalPasteboard.changeCount; }
}

size_t wt_clip_read_png(uint8_t *buffer, size_t capacity) {
    @autoreleasepool {
        NSData *data = [NSPasteboard.generalPasteboard dataForType:NSPasteboardTypePNG];
        if (buffer && data.length <= capacity && data.length > 0) {
            memcpy(buffer, data.bytes, data.length);
        }
        return data.length;
    }
}

uintptr_t wt_clip_capture(void) {
    __block WTTarget *target = NULL;
    void (^capture)(void) = ^{
        NSRunningApplication *front = NSWorkspace.sharedWorkspace.frontmostApplication;
        if (is_ignored_app(front)) return;
        record_external_app(front);
        target = calloc(1, sizeof(WTTarget));
        if (!target) return;
        target->pid = front.processIdentifier;
        if (g_last_external_window) {
            target->window = (AXUIElementRef)CFRetain(g_last_external_window);
        } else if (AXIsProcessTrusted()) {
            target->window = focused_window(target->pid);
        }
    };
    if (NSThread.isMainThread) capture(); else dispatch_sync(dispatch_get_main_queue(), capture);
    return (uintptr_t)target;
}

uintptr_t wt_clip_last_external(uint64_t *elapsed_ms) {
    __block WTTarget *target = NULL;
    __block uint64_t age = UINT64_MAX;
    void (^fetch)(void) = ^{
        if (g_last_external_pid <= 0) return;
        NSRunningApplication *app = [NSRunningApplication runningApplicationWithProcessIdentifier:g_last_external_pid];
        if (is_ignored_app(app)) return;
        target = calloc(1, sizeof(WTTarget));
        if (!target) return;
        target->pid = g_last_external_pid;
        NSTimeInterval delta = NSProcessInfo.processInfo.systemUptime - g_last_external_uptime;
        age = delta > 0 ? (uint64_t)(delta * 1000.0) : 0;
        if (g_last_external_window) {
            target->window = (AXUIElementRef)CFRetain(g_last_external_window);
        } else if (AXIsProcessTrusted()) {
            target->window = focused_window(target->pid);
        }
    };
    if (NSThread.isMainThread) fetch(); else dispatch_sync(dispatch_get_main_queue(), fetch);
    if (elapsed_ms) *elapsed_ms = age;
    return (uintptr_t)target;
}

void wt_clip_release(uintptr_t token) {
    WTTarget *target = (WTTarget *)token;
    if (!target) return;
    if (target->window) CFRelease(target->window);
    free(target);
}

bool wt_clip_ensure_permission(void) {
    if (AXIsProcessTrusted()) return true;
    void (^request_access)(void) = ^{
        if (!AXIsProcessTrusted()) {
            NSDictionary *options = @{(__bridge NSString *)kAXTrustedCheckOptionPrompt: @YES};
            AXIsProcessTrustedWithOptions((__bridge CFDictionaryRef)options);
        }
        if (!CGPreflightPostEventAccess()) {
            CGRequestPostEventAccess();
        }
    };
    if (NSThread.isMainThread) request_access();
    else dispatch_sync(dispatch_get_main_queue(), request_access);
    return AXIsProcessTrusted();
}

static void activate_target_app(NSRunningApplication *app, AXUIElementRef window) {
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
    if (@available(macOS 14.0, *)) {
        [NSApp yieldActivationToApplication:app];
    }
    [NSApp deactivate];
    [app activateWithOptions:NSApplicationActivateIgnoringOtherApps];
#pragma clang diagnostic pop
    if (window) {
        AXUIElementPerformAction(window, kAXRaiseAction);
        AXUIElementSetAttributeValue(window, kAXMainAttribute, kCFBooleanTrue);
    }
}

int wt_clip_restore(uintptr_t token) {
    WTTarget *target = (WTTarget *)token;
    if (!target) return 0;
    if (!wt_clip_ensure_permission()) return -1;
    __block int status = 0;
    void (^restore)(void) = ^{
        NSRunningApplication *app = [NSRunningApplication runningApplicationWithProcessIdentifier:target->pid];
        if (!app || app.terminated) return;
        if (!target->window) {
            target->window = focused_window(target->pid);
        } else {
            CFTypeRef role = NULL;
            AXError result = AXUIElementCopyAttributeValue(target->window, kAXRoleAttribute, &role);
            if (role) CFRelease(role);
            if (result == kAXErrorInvalidUIElement) {
                CFRelease(target->window);
                target->window = focused_window(target->pid);
            }
        }
        activate_target_app(app, target->window);
        status = 1;
    };
    if (NSThread.isMainThread) restore(); else dispatch_sync(dispatch_get_main_queue(), restore);
    return status;
}

int wt_clip_is_ready(uintptr_t token, bool retry_activate) {
    WTTarget *target = (WTTarget *)token;
    if (!target || !AXIsProcessTrusted()) return -1;
    __block int state = 0;
    void (^check)(void) = ^{
        NSRunningApplication *app = [NSRunningApplication runningApplicationWithProcessIdentifier:target->pid];
        if (!app || app.terminated) {
            state = -1;
            return;
        }
        NSRunningApplication *front = NSWorkspace.sharedWorkspace.frontmostApplication;
        if (!front || front.processIdentifier != target->pid) {
            if (retry_activate) {
                activate_target_app(app, target->window);
            }
            state = 0;
            return;
        }
        if (target->window) {
            AXUIElementRef current = focused_window(target->pid);
            if (current && !CFEqual(current, target->window)) {
                AXUIElementPerformAction(target->window, kAXRaiseAction);
                AXUIElementSetAttributeValue(target->window, kAXMainAttribute, kCFBooleanTrue);
            }
            if (current) CFRelease(current);
        }
        CGEventFlags mods = kCGEventFlagMaskCommand | kCGEventFlagMaskShift | kCGEventFlagMaskAlternate | kCGEventFlagMaskControl;
        if (CGEventSourceFlagsState(kCGEventSourceStateHIDSystemState) & mods) {
            state = 0;
            return;
        }
        state = 1;
    };
    if (NSThread.isMainThread) check(); else dispatch_sync(dispatch_get_main_queue(), check);
    return state;
}

bool wt_clip_paste(uintptr_t token) {
    WTTarget *target = (WTTarget *)token;
    if (!target || !AXIsProcessTrusted()) return false;
    __block BOOL can_send = NO;
    void (^verify)(void) = ^{
        NSRunningApplication *front = NSWorkspace.sharedWorkspace.frontmostApplication;
        if (!front || front.processIdentifier != target->pid) return;
        CGEventFlags mods = kCGEventFlagMaskCommand | kCGEventFlagMaskShift | kCGEventFlagMaskAlternate | kCGEventFlagMaskControl;
        if (CGEventSourceFlagsState(kCGEventSourceStateHIDSystemState) & mods) return;
        can_send = YES;
    };
    if (NSThread.isMainThread) verify(); else dispatch_sync(dispatch_get_main_queue(), verify);
    if (!can_send) return false;

    CGEventSourceRef source = CGEventSourceCreate(kCGEventSourceStatePrivate);
    CGEventRef down = CGEventCreateKeyboardEvent(source, (CGKeyCode)9, true);
    CGEventRef up = CGEventCreateKeyboardEvent(source, (CGKeyCode)9, false);
    bool sent = false;
    if (down && up) {
        CGEventSetFlags(down, kCGEventFlagMaskCommand);
        CGEventSetFlags(up, kCGEventFlagMaskCommand);
        CGEventPost(kCGHIDEventTap, down);
        usleep(2000);
        CGEventPost(kCGHIDEventTap, up);
        sent = true;
    }
    if (down) CFRelease(down);
    if (up) CFRelease(up);
    if (source) CFRelease(source);
    return sent;
}

@interface WTClipboardDragSource : NSObject <NSDraggingSource>
@end
@implementation WTClipboardDragSource
- (NSDragOperation)draggingSession:(NSDraggingSession *)session sourceOperationMaskForDraggingContext:(NSDraggingContext)context {
    return NSDragOperationCopy;
}
@end

bool wt_clip_drag(void *handle, const char *const *paths, size_t count, const uint8_t *image, size_t length) {
    @autoreleasepool {
        if (!(NSEvent.pressedMouseButtons & 1)) return false;
        NSWindow *window = (__bridge NSWindow *)handle;
        NSView *view = window.contentView;
        if (!view) return false;
        NSMutableArray<NSDraggingItem *> *items = [NSMutableArray array];
        NSPoint location = [window convertPointFromScreen:NSEvent.mouseLocation];
        NSPoint viewLocation = [view convertPoint:location fromView:nil];
        NSRect bounds = NSMakeRect(viewLocation.x - 20, viewLocation.y - 20, 40, 40);
        if (image && length) {
            NSData *bytes = [NSData dataWithBytes:image length:length];
            NSImage *preview = [[NSImage alloc] initWithData:bytes];
            if (!preview) return false;
            NSPasteboardItem *payload = [[NSPasteboardItem alloc] init];
            [payload setData:bytes forType:NSPasteboardTypePNG];
            NSDraggingItem *item = [[NSDraggingItem alloc] initWithPasteboardWriter:payload];
            [item setDraggingFrame:bounds contents:preview];
            [items addObject:item];
        } else {
            for (size_t index = 0; index < count; index++) {
                NSString *path = [[NSFileManager defaultManager] stringWithFileSystemRepresentation:paths[index] length:strlen(paths[index])];
                if (!path) return false;
                NSURL *url = [NSURL fileURLWithPath:path];
                NSDraggingItem *item = [[NSDraggingItem alloc] initWithPasteboardWriter:url];
                [item setDraggingFrame:bounds contents:[NSWorkspace.sharedWorkspace iconForFile:path]];
                [items addObject:item];
            }
        }
        if (!items.count) return false;
        NSEvent *event = [NSEvent mouseEventWithType:NSEventTypeLeftMouseDragged location:location
           modifierFlags:NSEvent.modifierFlags timestamp:NSProcessInfo.processInfo.systemUptime
           windowNumber:window.windowNumber context:nil eventNumber:0 clickCount:1 pressure:1.0];
        if (!event) return false;
        static WTClipboardDragSource *source;
        if (!source) source = [[WTClipboardDragSource alloc] init];
        [view beginDraggingSessionWithItems:items event:event source:source];
        return true;
    }
}
