#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#import <ScreenCaptureKit/ScreenCaptureKit.h>
#include <dlfcn.h>
#include <stdint.h>

typedef struct {
    uint32_t id, pixelWidth, pixelHeight;
    double x, y, width, height;
} WTDisplay;

typedef struct {
    double x, y, width, height;
} WTWindowRegion;

size_t wt_screenshot_window_regions(WTWindowRegion *output, size_t capacity) {
    @autoreleasepool {
        NSArray *windows = CFBridgingRelease(CGWindowListCopyWindowInfo(
            kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements, kCGNullWindowID));
        size_t used = 0;
        for (NSDictionary *window in windows) {
            if (used == capacity) break;
            NSInteger layer = [window[(__bridge NSString *)kCGWindowLayer] integerValue];
            if (layer < 0 || layer >= CGWindowLevelForKey(kCGScreenSaverWindowLevelKey)
                || [window[(__bridge NSString *)kCGWindowAlpha] doubleValue] <= 0.01) continue;
            NSDictionary *description = window[(__bridge NSString *)kCGWindowBounds];
            CGRect bounds;
            if (!description || !CGRectMakeWithDictionaryRepresentation((__bridge CFDictionaryRef)description, &bounds)
                || bounds.size.width < 24 || bounds.size.height < 24) continue;
            output[used++] = (WTWindowRegion){bounds.origin.x, bounds.origin.y, bounds.size.width, bounds.size.height};
        }
        return used;
    }
}

size_t wt_screenshot_displays(WTDisplay *output, size_t capacity) {
    CGDirectDisplayID ids[64];
    uint32_t count = 0;
    if (CGGetActiveDisplayList(64, ids, &count) != kCGErrorSuccess || count > capacity) return 0;
    size_t used = 0;
    for (uint32_t i = 0; i < count; i++) {
        if (CGDisplayIsInMirrorSet(ids[i]) && CGDisplayMirrorsDisplay(ids[i]) != kCGNullDirectDisplay) continue;
        CGRect bounds = CGDisplayBounds(ids[i]);
        CGDisplayModeRef mode = CGDisplayCopyDisplayMode(ids[i]);
        if (!mode || CGRectIsEmpty(bounds)) {
            if (mode) CGDisplayModeRelease(mode);
            return 0;
        }
        output[used++] = (WTDisplay){ ids[i], (uint32_t)CGDisplayModeGetPixelWidth(mode),
            (uint32_t)CGDisplayModeGetPixelHeight(mode), bounds.origin.x, bounds.origin.y,
            bounds.size.width, bounds.size.height };
        CGDisplayModeRelease(mode);
    }
    return used;
}

static bool drawImage(CGImageRef image, WTDisplay display, uint8_t *buffer) {
    if (!image || CGImageGetWidth(image) != display.pixelWidth || CGImageGetHeight(image) != display.pixelHeight) return false;
    CGColorSpaceRef space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    if (!space) return false;
    CGContextRef context = CGBitmapContextCreate(buffer, display.pixelWidth, display.pixelHeight,
        8, (size_t)display.pixelWidth * 4, space, kCGImageAlphaNoneSkipLast | kCGBitmapByteOrder32Big);
    CGColorSpaceRelease(space);
    if (!context) return false;
    CGContextSetBlendMode(context, kCGBlendModeCopy);
    CGContextDrawImage(context, CGRectMake(0, 0, display.pixelWidth, display.pixelHeight), image);
    CGContextRelease(context);
    size_t length = (size_t)display.pixelWidth * display.pixelHeight * 4;
    for (size_t i = 3; i < length; i += 4) buffer[i] = 255;
    return true;
}

static void logCaptureError(NSString *operation, NSError *error) {
    if (error) {
        NSLog(@"[WorkTool screenshot] %@ failed: domain=%@ code=%ld",
            operation, error.domain, (long)error.code);
    } else {
        NSLog(@"[WorkTool screenshot] %@ failed without an NSError", operation);
    }
}

static NSArray *captureModern(const WTDisplay *displays, size_t count) API_AVAILABLE(macos(14.0)) {
    // Lazy-load the framework so the same binary launches on macOS 12.0.
    static dispatch_once_t once;
    dispatch_once(&once, ^{ dlopen("/System/Library/Frameworks/ScreenCaptureKit.framework/ScreenCaptureKit", RTLD_LAZY | RTLD_LOCAL); });
    Class contentClass = NSClassFromString(@"SCShareableContent");
    Class filterClass = NSClassFromString(@"SCContentFilter");
    Class configClass = NSClassFromString(@"SCStreamConfiguration");
    Class managerClass = NSClassFromString(@"SCScreenshotManager");
    if (!contentClass || !filterClass || !configClass || !managerClass) return nil;

    __block SCShareableContent *content;
    dispatch_semaphore_t ready = dispatch_semaphore_create(0);
    [contentClass getShareableContentExcludingDesktopWindows:NO onScreenWindowsOnly:YES
        completionHandler:^(SCShareableContent *result, NSError *error) {
            content = result;
            if (!result) logCaptureError(@"获取可共享屏幕内容", error);
            dispatch_semaphore_signal(ready);
        }];
    if (dispatch_semaphore_wait(ready, dispatch_time(DISPATCH_TIME_NOW, 5 * NSEC_PER_SEC)) != 0) {
        NSLog(@"[WorkTool screenshot] ScreenCaptureKit shareable content timed out");
        return nil;
    }
    if (!content) return nil;

    NSMutableArray *images = [NSMutableArray arrayWithCapacity:count];
    for (size_t i = 0; i < count; i++) [images addObject:NSNull.null];
    dispatch_group_t group = dispatch_group_create();
    for (size_t i = 0; i < count; i++) {
        WTDisplay display = displays[i];
        SCDisplay *source = nil;
        for (SCDisplay *item in content.displays) {
            if (item.displayID == display.id) { source = item; break; }
        }
        if (!source) {
            NSLog(@"[WorkTool screenshot] display %u was not returned by ScreenCaptureKit", display.id);
            return nil;
        }
        SCContentFilter *filter = [[filterClass alloc] initWithDisplay:source excludingWindows:@[]];
        SCStreamConfiguration *config = [[configClass alloc] init];
        config.width = display.pixelWidth;
        config.height = display.pixelHeight;
        config.showsCursor = NO;
        dispatch_group_enter(group);
        [managerClass captureImageWithFilter:filter configuration:config
            completionHandler:^(CGImageRef image, NSError *error) {
                if (image) {
                    @synchronized (images) { images[i] = (__bridge id)image; }
                } else {
                    logCaptureError(@"采集显示器画面", error);
                }
                dispatch_group_leave(group);
            }];
    }
    if (dispatch_group_wait(group, dispatch_time(DISPATCH_TIME_NOW, 8 * NSEC_PER_SEC)) != 0) {
        NSLog(@"[WorkTool screenshot] ScreenCaptureKit image capture timed out");
        return nil;
    }
    return images;
}

int32_t wt_screenshot_capture(const WTDisplay *displays, size_t count, uint8_t *const *buffers) {
    @autoreleasepool {
        if (!CGPreflightScreenCaptureAccess()) {
            CGRequestScreenCaptureAccess();
            if (!CGPreflightScreenCaptureAccess()) return 1;
        }
        if (@available(macOS 14.0, *)) {
            NSArray *images = captureModern(displays, count);
            if (!images) return 2;
            for (size_t i = 0; i < count; i++) {
                id image = images[i];
                if (image == NSNull.null || !drawImage((__bridge CGImageRef)image, displays[i], buffers[i])) return 2;
            }
        } else {
            // New SDKs hide this deprecated entry point, which remains available on macOS 12–13.
            CGImageRef (*legacyCapture)(CGDirectDisplayID) = dlsym(RTLD_DEFAULT, "CGDisplayCreateImage");
            if (!legacyCapture) return 2;
            for (size_t i = 0; i < count; i++) {
                CGImageRef image = legacyCapture(displays[i].id);
                bool success = drawImage(image, displays[i], buffers[i]);
                if (image) CGImageRelease(image);
                if (!success) return 2;
            }
        }
        return 0;
    }
}

void wt_screenshot_place(void *handle, double x, double y, double width, double height, bool overlay) {
    NSWindow *window = (__bridge NSWindow *)handle;
    double primaryTop = NSMaxY(NSScreen.screens.firstObject.frame);
    if (overlay) {
        window.level = CGWindowLevelForKey(kCGScreenSaverWindowLevelKey);
        window.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces | NSWindowCollectionBehaviorFullScreenAuxiliary;
    }
    [window setFrame:NSMakeRect(x, primaryTop - y - height, width, height) display:NO];
}

void wt_screenshot_cursor(double *x, double *y) {
    NSPoint point = NSEvent.mouseLocation;
    *x = point.x;
    *y = NSMaxY(NSScreen.screens.firstObject.frame) - point.y;
}

void wt_screenshot_drag(void *handle) {
    NSWindow *window = (__bridge NSWindow *)handle;
    if (!(NSEvent.pressedMouseButtons & 1)) return;
    NSEvent *event = [NSEvent mouseEventWithType:NSEventTypeLeftMouseDown
        location:window.mouseLocationOutsideOfEventStream modifierFlags:0
        timestamp:NSProcessInfo.processInfo.systemUptime windowNumber:window.windowNumber
        context:nil eventNumber:0 clickCount:1 pressure:1];
    if (event) [window performWindowDragWithEvent:event];
}
