#import <AppKit/AppKit.h>
#import <QuartzCore/QuartzCore.h>
#include <math.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef void (*WTFloatingCallback)(void *context);

@interface WTFloatingButtonView : NSView
- (instancetype)initWithFrame:(NSRect)frame
                        image:(NSImage *)image
                      context:(void *)context
                      onPress:(WTFloatingCallback)onPress
                    onRelease:(WTFloatingCallback)onRelease
                    onDestroy:(WTFloatingCallback)onDestroy;
@end

@implementation WTFloatingButtonView {
    NSImage *_image;
    CALayer *_iconLayer;
    NSTrackingArea *_trackingArea;
    void *_context;
    WTFloatingCallback _onPress;
    WTFloatingCallback _onRelease;
    WTFloatingCallback _onDestroy;
    BOOL _hovered;
    BOOL _pressed;
}

- (instancetype)initWithFrame:(NSRect)frame
                        image:(NSImage *)image
                      context:(void *)context
                      onPress:(WTFloatingCallback)onPress
                    onRelease:(WTFloatingCallback)onRelease
                    onDestroy:(WTFloatingCallback)onDestroy {
    self = [super initWithFrame:frame];
    if (self) {
        _image = image;
        _context = context;
        _onPress = onPress;
        _onRelease = onRelease;
        _onDestroy = onDestroy;
        self.wantsLayer = YES;
        self.layer.backgroundColor = NSColor.clearColor.CGColor;
        self.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
        self.toolTip = @"应用列表 · 点击打开，拖动贴边";

        _iconLayer = [CALayer layer];
        _iconLayer.bounds = CGRectMake(0.0, 0.0, 54.0, 54.0);
        _iconLayer.position = CGPointMake(32.0, 32.0);
        _iconLayer.cornerRadius = 27.0;
        _iconLayer.masksToBounds = YES;
        _iconLayer.contentsGravity = kCAGravityResizeAspectFill;
        [self updateLayerImage];
        [self.layer addSublayer:_iconLayer];
    }
    return self;
}

- (void)dealloc {
    if (_onDestroy && _context) {
        _onDestroy(_context);
        _context = NULL;
    }
}

- (void)updateLayerImage {
    CGFloat scale = self.window.backingScaleFactor;
    if (scale <= 0.0) {
        scale = NSScreen.mainScreen.backingScaleFactor;
    }
    if (scale <= 0.0) {
        scale = 2.0;
    }
    _iconLayer.contentsScale = scale;
    NSRect proposed = NSMakeRect(0.0, 0.0, 54.0, 54.0);
    CGImageRef cgImage = [_image CGImageForProposedRect:&proposed context:nil hints:nil];
    if (cgImage) {
        _iconLayer.contents = (__bridge id)cgImage;
    }
}

- (void)viewDidMoveToWindow {
    [super viewDidMoveToWindow];
    if (self.window) {
        [self updateLayerImage];
    }
}

- (void)viewDidChangeBackingProperties {
    [super viewDidChangeBackingProperties];
    [self updateLayerImage];
}

- (void)setFrameSize:(NSSize)newSize {
    [super setFrameSize:newSize];
    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    _iconLayer.position = CGPointMake(newSize.width * 0.5, newSize.height * 0.5);
    [CATransaction commit];
}

- (void)updateTrackingAreas {
    [super updateTrackingAreas];
    if (_trackingArea) {
        [self removeTrackingArea:_trackingArea];
    }
    NSTrackingAreaOptions options = NSTrackingMouseEnteredAndExited
        | NSTrackingMouseMoved
        | NSTrackingCursorUpdate
        | NSTrackingActiveAlways
        | NSTrackingInVisibleRect;
    _trackingArea = [[NSTrackingArea alloc] initWithRect:NSZeroRect
                                                 options:options
                                                   owner:self
                                                userInfo:nil];
    [self addTrackingArea:_trackingArea];
}

- (BOOL)pointInCircle:(NSPoint)point {
    CGFloat dx = point.x - self.bounds.size.width * 0.5;
    CGFloat dy = point.y - self.bounds.size.height * 0.5;
    CGFloat radius = _hovered ? 29.0 : 27.0;
    return (dx * dx + dy * dy) <= (radius * radius);
}

- (void)setHovered:(BOOL)hovered {
    if (_hovered == hovered) return;
    _hovered = hovered;
    CATransform3D target = hovered
        ? CATransform3DScale(CATransform3DMakeTranslation(0.0, 2.0, 0.0), 1.07, 1.07, 1.0)
        : CATransform3DIdentity;
    [CATransaction begin];
    [CATransaction setAnimationDuration:0.18];
    [CATransaction setAnimationTimingFunction:
        [CAMediaTimingFunction functionWithControlPoints:0.2f :0.8f :0.2f :1.0f]];
    _iconLayer.transform = target;
    [CATransaction commit];
}

- (void)syncHoverWithEvent:(NSEvent *)event {
    NSPoint point = [self convertPoint:event.locationInWindow fromView:nil];
    BOOL inside = [self pointInCircle:point];
    [self setHovered:inside];
    if (_pressed) {
        [NSCursor.closedHandCursor set];
    } else if (inside) {
        [NSCursor.openHandCursor set];
    } else {
        [NSCursor.arrowCursor set];
    }
}

- (BOOL)acceptsFirstMouse:(NSEvent *)event {
    return YES;
}

- (BOOL)mouseDownCanMoveWindow {
    return NO;
}

- (void)cursorUpdate:(NSEvent *)event {
    [self syncHoverWithEvent:event];
}

- (void)mouseEntered:(NSEvent *)event {
    [self syncHoverWithEvent:event];
}

- (void)mouseMoved:(NSEvent *)event {
    [self syncHoverWithEvent:event];
}

- (void)mouseExited:(NSEvent *)event {
    if (!_pressed) {
        [self setHovered:NO];
        [NSCursor.arrowCursor set];
    }
}

- (void)mouseDown:(NSEvent *)event {
    NSPoint point = [self convertPoint:event.locationInWindow fromView:nil];
    if (![self pointInCircle:point]) return;
    _pressed = YES;
    [self setHovered:YES];
    [NSCursor.closedHandCursor set];
    if (_onPress) {
        _onPress(_context);
    }
}

- (void)mouseUp:(NSEvent *)event {
    if (!_pressed) return;
    _pressed = NO;
    [self syncHoverWithEvent:event];
    if (_onRelease) {
        _onRelease(_context);
    }
}

- (BOOL)isAccessibilityElement {
    return YES;
}

- (NSAccessibilityRole)accessibilityRole {
    return NSAccessibilityButtonRole;
}

- (NSString *)accessibilityLabel {
    return @"打开应用列表，按住拖动";
}

- (BOOL)accessibilityPerformPress {
    if (_onPress) _onPress(_context);
    if (_onRelease) _onRelease(_context);
    return YES;
}
@end

bool wt_floating_attach(
    void *ns_window,
    const uint8_t *png_bytes,
    size_t png_length,
    void *context,
    WTFloatingCallback on_press,
    WTFloatingCallback on_release,
    WTFloatingCallback on_destroy
) {
    if (!ns_window || !png_bytes || png_length == 0) {
        if (on_destroy && context) on_destroy(context);
        return false;
    }
    __block bool attached = false;
    void (^attach)(void) = ^{
        @autoreleasepool {
            NSWindow *window = (__bridge NSWindow *)ns_window;
            NSView *contentView = window.contentView;
            NSData *data = [NSData dataWithBytes:png_bytes length:png_length];
            NSImage *image = [[NSImage alloc] initWithData:data];
            if (!contentView || !image) {
                if (on_destroy && context) on_destroy(context);
                return;
            }
            window.opaque = NO;
            window.backgroundColor = NSColor.clearColor;
            window.hasShadow = NO;
            WTFloatingButtonView *button =
                [[WTFloatingButtonView alloc] initWithFrame:contentView.bounds
                                                      image:image
                                                    context:context
                                                    onPress:on_press
                                                  onRelease:on_release
                                                  onDestroy:on_destroy];
            [contentView addSubview:button];
            attached = true;
        }
    };
    if (NSThread.isMainThread) {
        attach();
    } else {
        dispatch_sync(dispatch_get_main_queue(), attach);
    }
    return attached;
}
