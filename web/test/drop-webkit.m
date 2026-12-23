// Lets files go over a page in WebKit, as the Finder would, and prints what a
// script then says, as Playwright can't drop files. It moves no mouse and shows
// no window. browser.mjs builds and starts it, with Playwright's WebKit.
//
//     drop-webkit PAGE SCRIPT FILE...
//
// SCRIPT is the body of an async function that returns a string. It ends with 1
// if that fails, 2 if it takes too long, and 3 if the page takes no files.

#import <Cocoa/Cocoa.h>
#import <WebKit/WebKit.h>

@interface Drag : NSObject <NSDraggingInfo>
@property NSPasteboard *board;
@property NSWindow *window;
@property NSPoint at;
@end
@implementation Drag
@synthesize draggingFormation, animatesToDestination, numberOfValidItemsForDrop;
- (NSWindow *)draggingDestinationWindow { return self.window; }
- (NSDragOperation)draggingSourceOperationMask { return NSDragOperationCopy; }
- (NSPoint)draggingLocation { return self.at; }
- (NSPoint)draggedImageLocation { return self.at; }
- (NSImage *)draggedImage { return nil; }
- (NSPasteboard *)draggingPasteboard { return self.board; }
- (id)draggingSource { return nil; }
- (NSInteger)draggingSequenceNumber { return 1; }
- (void)slideDraggedImageTo:(NSPoint)point {}
- (NSSpringLoadingHighlight)springLoadingHighlight { return NSSpringLoadingHighlightNone; }
- (void)resetSpringLoading {}
- (void)enumerateDraggingItemsWithOptions:(NSDraggingItemEnumerationOptions)options forView:(NSView *)view classes:(NSArray<Class> *)classes searchOptions:(NSDictionary *)search usingBlock:(void (^)(NSDraggingItem *, NSInteger, BOOL *))block {}
@end

static void after(double seconds, dispatch_block_t block) {
  dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(seconds * NSEC_PER_SEC)), dispatch_get_main_queue(), block);
}

@interface Tester : NSObject <WKNavigationDelegate>
@property WKWebView *view;
@property NSArray<NSString *> *words;
@end
@implementation Tester
- (void)webView:(WKWebView *)view didFinishNavigation:(WKNavigation *)navigation {
  after(1, ^{
    Drag *drag = [Drag new];
    drag.board = [NSPasteboard pasteboardWithUniqueName];
    NSMutableArray *urls = [NSMutableArray new];
    for (NSUInteger i = 3; i < self.words.count; i++) [urls addObject:[NSURL fileURLWithPath:self.words[i]]];
    [drag.board clearContents];
    [drag.board writeObjects:urls];
    drag.window = view.window;
    drag.at = NSMakePoint(NSMidX(view.bounds), NSMidY(view.bounds));
    id<NSDraggingDestination> to = (id)view;
    [to draggingEntered:drag];
    after(0.5, ^{
      [to draggingUpdated:drag];
      after(0.5, ^{
        // The first answer comes before the page was asked.
        if ([to draggingUpdated:drag] == NSDragOperationNone) exit(3);
        if ([to prepareForDragOperation:drag]) [to performDragOperation:drag];
        [view callAsyncJavaScript:self.words[2] arguments:nil inFrame:nil inContentWorld:WKContentWorld.pageWorld completionHandler:^(id answer, NSError *error) {
          printf("%s\n", [(error ? error.description : [answer description]) UTF8String]);
          [drag.board releaseGlobally];
          exit(error ? 1 : 0);
        }];
      });
    });
  });
}
@end

int main(void) {
  @autoreleasepool {
    [NSApplication sharedApplication].activationPolicy = NSApplicationActivationPolicyProhibited;
    Tester *tester = [Tester new];
    tester.words = NSProcessInfo.processInfo.arguments;
    WKWebViewConfiguration *how = [WKWebViewConfiguration new];
    how.websiteDataStore = WKWebsiteDataStore.nonPersistentDataStore;
    tester.view = [[WKWebView alloc] initWithFrame:NSMakeRect(0, 0, 1300, 900) configuration:how];
    tester.view.navigationDelegate = tester;
    NSWindow *window = [[NSWindow alloc] initWithContentRect:tester.view.frame styleMask:NSWindowStyleMaskBorderless backing:NSBackingStoreBuffered defer:NO];
    window.contentView = tester.view;
    NSURL *page = [NSURL URLWithString:tester.words[1]];
    if (page.isFileURL) [tester.view loadFileURL:page allowingReadAccessToURL:page];
    else [tester.view loadRequest:[NSURLRequest requestWithURL:page]];
    after(60, ^{ fprintf(stderr, "not in time\n"); exit(2); });
    [NSApp run];
  }
}
