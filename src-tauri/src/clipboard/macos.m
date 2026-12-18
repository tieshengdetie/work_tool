#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

void wt_set_application_icon(const uint8_t *bytes, size_t length) {
    @autoreleasepool {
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

static AXUIElementRef focused_window(pid_t pid) {
    AXUIElementRef application = AXUIElementCreateApplication(pid);
    CFTypeRef window = NULL;
    AXUIElementCopyAttributeValue(application, kAXFocusedWindowAttribute, &window);
    CFRelease(application);
    return (AXUIElementRef)window;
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
        pid_t pid = NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier;
        if (pid <= 0 || pid == getpid()) return;
        target = calloc(1, sizeof(WTTarget));
        if (!target) return;
        target->pid = pid;
        if (AXIsProcessTrusted()) target->window = focused_window(pid);
    };
    if (NSThread.isMainThread) capture(); else dispatch_sync(dispatch_get_main_queue(), capture);
    return (uintptr_t)target;
}

void wt_clip_release(uintptr_t token) {
    WTTarget *target = (WTTarget *)token;
    if (target->window) CFRelease(target->window);
    free(target);
}

bool wt_clip_restore(uintptr_t token) {
    WTTarget *target = (WTTarget *)token;
    if (!target->window || !AXIsProcessTrusted() || !CGPreflightPostEventAccess()) return false;
    __block BOOL restored = NO;
    void (^restore)(void) = ^{
        NSRunningApplication *app = [NSRunningApplication runningApplicationWithProcessIdentifier:target->pid];
        if (!app || app.terminated) return;
        CFTypeRef role = NULL;
        AXError result = AXUIElementCopyAttributeValue(target->window, kAXRoleAttribute, &role);
        if (role) CFRelease(role);
        if (result != kAXErrorSuccess) return;
        if (!app.active && ![app activateWithOptions:0]) return;
        AXUIElementPerformAction(target->window, kAXRaiseAction);
        AXUIElementSetAttributeValue(target->window, kAXMainAttribute, kCFBooleanTrue);
        restored = YES;
    };
    if (NSThread.isMainThread) restore(); else dispatch_sync(dispatch_get_main_queue(), restore);
    return restored;
}

bool wt_clip_paste(uintptr_t token) {
    WTTarget *target = (WTTarget *)token;
    if (!target->window || !AXIsProcessTrusted() || !CGPreflightPostEventAccess()) return false;
    __block BOOL sent = NO;
    void (^paste)(void) = ^{
        if (NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier != target->pid) return;
        AXUIElementRef current = focused_window(target->pid);
        BOOL matches = current && CFEqual(current, target->window);
        if (current) CFRelease(current);
        CGEventFlags mods = kCGEventFlagMaskCommand | kCGEventFlagMaskShift | kCGEventFlagMaskAlternate | kCGEventFlagMaskControl;
        if (!matches || (CGEventSourceFlagsState(kCGEventSourceStateCombinedSessionState) & mods)) return;
        CGEventRef down = CGEventCreateKeyboardEvent(NULL, 9, true);
        CGEventRef up = CGEventCreateKeyboardEvent(NULL, 9, false);
        if (down && up) {
            CGEventSetFlags(down, kCGEventFlagMaskCommand);
            CGEventSetFlags(up, kCGEventFlagMaskCommand);
            CGEventPostToPid(target->pid, down);
            CGEventPostToPid(target->pid, up);
            sent = YES;
        }
        if (down) CFRelease(down);
        if (up) CFRelease(up);
    };
    if (NSThread.isMainThread) paste(); else dispatch_sync(dispatch_get_main_queue(), paste);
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
