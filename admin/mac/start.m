// What a double click on the app starts on a Mac. It starts `alola-admin`, which is beside it and
// opens the page in the browser. It gives the Dock an icon to end it with, and a click on
// that icon opens the page again. scripts/release.py builds it.

#import <Cocoa/Cocoa.h>
#import <signal.h>

static NSString *const PROGRAM = @"alola-admin";

/// How much of the output is kept, for the address and for what went wrong.
static const NSUInteger MOST = 64 * 1024;

@interface Starter : NSObject <NSApplicationDelegate>
@end

@implementation Starter {
    NSTask *_program;
    NSMutableString *_said, *_errors;
    dispatch_source_t _signal;
    id _awake;
    BOOL _isEnding;
}

- (NSString *)name {
    return [NSBundle.mainBundle objectForInfoDictionaryKey:@"CFBundleName"] ?: PROGRAM;
}

- (NSArray<NSString *> *)arguments {
    NSArray<NSString *> *all = NSProcessInfo.processInfo.arguments;
    return [all subarrayWithRange:NSMakeRange(1, all.count - 1)];
}

- (void)applicationDidFinishLaunching:(NSNotification *)about {
    [self makeMenu];
    // Without a window, the system would slow both down, also while a site is being published.
    _awake = [NSProcessInfo.processInfo
        beginActivityWithOptions:NSActivityUserInitiatedAllowingIdleSystemSleep
                          reason:@"The browser shows its page"];
    _said = [NSMutableString new];
    _errors = [NSMutableString new];
    _program = [NSTask new];
    NSString *folder = NSBundle.mainBundle.executablePath.stringByDeletingLastPathComponent;
    _program.executableURL = [NSURL fileURLWithPath:[folder stringByAppendingPathComponent:PROGRAM]];
    _program.arguments = self.arguments;
    _program.standardInput = NSFileHandle.fileHandleWithNullDevice;
    _program.standardOutput = [self pipeTo:_said andTo:NSFileHandle.fileHandleWithStandardOutput];
    _program.standardError = [self pipeTo:_errors andTo:NSFileHandle.fileHandleWithStandardError];
    _program.terminationHandler = ^(NSTask *task) {
        // After the last of its output, which comes the same way.
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC / 5), dispatch_get_main_queue(), ^{
            [self ended];
        });
    };
    NSError *error;
    if (![_program launchAndReturnError:&error]) {
        _program = nil;
        [_errors setString:error.localizedDescription];
        [self ended];
        return;
    }
    // Only now, as the program would start with the signal ignored too.
    signal(SIGTERM, SIG_IGN);
    _signal = dispatch_source_create(DISPATCH_SOURCE_TYPE_SIGNAL, SIGTERM, 0, dispatch_get_main_queue());
    dispatch_source_set_event_handler(_signal, ^{
        // Later, as nothing else of this queue is heard until this is done.
        [NSApp performSelector:@selector(terminate:) withObject:nil afterDelay:0];
    });
    dispatch_resume(_signal);
}

/// Keeps the start of what is said, and passes all of it on.
- (NSPipe *)pipeTo:(NSMutableString *)kept andTo:(NSFileHandle *)out {
    NSPipe *pipe = [NSPipe pipe];
    pipe.fileHandleForReading.readabilityHandler = ^(NSFileHandle *from) {
        NSData *part = from.availableData;
        if (part.length == 0) {
            from.readabilityHandler = nil;
            return;
        }
        [out writeData:part error:nil];
        NSString *text = [[NSString alloc] initWithData:part encoding:NSUTF8StringEncoding];
        dispatch_async(dispatch_get_main_queue(), ^{
            if (text && kept.length < MOST) [kept appendString:text];
        });
    };
    return pipe;
}

/// The last address that the program says. It has the secret, so it goes to the browser as an
/// event, and never into the arguments of a program, which others on this computer can see.
- (NSURL *)address {
    NSCharacterSet *blanks = NSCharacterSet.whitespaceAndNewlineCharacterSet;
    NSArray<NSString *> *words = [_said componentsSeparatedByCharactersInSet:blanks];
    for (NSString *word in words.reverseObjectEnumerator) {
        if ([word hasPrefix:@"http://127.0.0.1:"]) return [NSURL URLWithString:word];
    }
    return nil;
}

- (void)openPage:(id)sender {
    NSURL *address = self.address;
    if (address && ![self.arguments containsObject:@"--no-browser"]) [NSWorkspace.sharedWorkspace openURL:address];
}

- (BOOL)applicationShouldHandleReopen:(NSApplication *)app hasVisibleWindows:(BOOL)has {
    [self openPage:nil];
    return NO;
}

/// The program first writes what it has begun.
- (NSApplicationTerminateReply)applicationShouldTerminate:(NSApplication *)app {
    if (!_program.isRunning) return NSTerminateNow;
    if (!_isEnding) [_program terminate];
    _isEnding = YES;
    return NSTerminateLater;
}

- (void)ended {
    if (_isEnding) {
        [NSApp replyToApplicationShouldTerminate:YES];
        return;
    }
    // Its page has ended it, or another one was running already and has shown its page.
    if (_program && _program.terminationReason == NSTaskTerminationReasonExit && _program.terminationStatus == 0) {
        exit(EXIT_SUCCESS);
    }
    if (![self.arguments containsObject:@"--no-browser"]) {
        NSAlert *alert = [NSAlert new];
        alert.messageText = [NSString stringWithFormat:@"%@ has stopped", self.name];
        NSString *text = [_errors stringByReplacingOccurrencesOfString:[PROGRAM stringByAppendingString:@": "] withString:@""];
        alert.informativeText = [text substringToIndex:MIN(text.length, 1000)];
        [NSApp activateIgnoringOtherApps:YES];
        [alert runModal];
    }
    exit(EXIT_FAILURE);
}

- (void)makeMenu {
    NSMenu *menu = [NSMenu new];
    [menu addItemWithTitle:@"Open the Page Again" action:@selector(openPage:) keyEquivalent:@"o"].target = self;
    [menu addItem:NSMenuItem.separatorItem];
    NSString *quit = [NSString stringWithFormat:@"Quit %@", self.name];
    [menu addItemWithTitle:quit action:@selector(terminate:) keyEquivalent:@"q"];
    NSMenu *bar = [NSMenu new];
    [bar addItem:[NSMenuItem new]];
    bar.itemArray.firstObject.submenu = menu;
    NSApp.mainMenu = bar;
}

@end

int main(void) {
    @autoreleasepool {
        NSApplication *app = NSApplication.sharedApplication;
        Starter *starter = [Starter new];
        app.delegate = starter;
        // The same outside of its folder, as when the release tries it.
        [app setActivationPolicy:NSApplicationActivationPolicyRegular];
        [app run];
    }
    return EXIT_SUCCESS;
}
