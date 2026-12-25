// Can a window of ours be seen on the lock screen, and does it get clicks there?
#import <Cocoa/Cocoa.h>
#import <dlfcn.h>
@interface P : NSPanel @end
@implementation P - (BOOL)canBecomeKeyWindow { return YES; } @end
@interface D : NSObject { NSPanel *w; NSTextField *t; int n; } @end
@implementation D
- (void)hit:(id)s { printf("CLICKED %d\n", ++n); fflush(stdout); t.stringValue = [NSString stringWithFormat:@"clicked %d times", n]; }
- (void)locked:(NSNotification *)x { printf("told: %s\n", x.name.UTF8String); fflush(stdout); }
- (void)start:(int)level {
  NSRect s = NSScreen.mainScreen.frame; w = [[P alloc] initWithContentRect:NSMakeRect(NSMidX(s) - 160, NSMidY(s) - 60, 320, 120) styleMask:NSWindowStyleMaskBorderless | NSWindowStyleMaskNonactivatingPanel backing:NSBackingStoreBuffered defer:NO];
  w.backgroundColor = NSColor.systemPinkColor; w.level = NSScreenSaverWindowLevel; w.canHide = NO; w.hidesOnDeactivate = NO; w.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces | NSWindowCollectionBehaviorFullScreenAuxiliary | NSWindowCollectionBehaviorStationary;
  t = [NSTextField labelWithString:@"not clicked yet"]; t.frame = NSMakeRect(20, 80, 280, 24); [w.contentView addSubview:t]; NSButton *b = [NSButton buttonWithTitle:@"Press me" target:self action:@selector(hit:)]; b.frame = NSMakeRect(90, 20, 140, 40); [w.contentView addSubview:b];
  for (NSString *k in @[@"com.apple.screenIsLocked", @"com.apple.screenIsUnlocked"]) [NSDistributedNotificationCenter.defaultCenter addObserver:self selector:@selector(locked:) name:k object:nil suspensionBehavior:NSNotificationSuspensionBehaviorDeliverImmediately];
  [w orderFrontRegardless]; if (!level) return;
  void *h = dlopen("/System/Library/PrivateFrameworks/SkyLight.framework/SkyLight", RTLD_LAZY); int (*cid)(void) = dlsym(h, "SLSMainConnectionID"); uint64_t (*make)(int, int, int) = dlsym(h, "SLSSpaceCreate"); int (*lift)(int, uint64_t, int) = dlsym(h, "SLSSpaceSetAbsoluteLevel"); int (*show)(int, CFArrayRef) = dlsym(h, "SLSShowSpaces"); int (*add)(int, uint64_t, CFArrayRef, int) = dlsym(h, "SLSSpaceAddWindowsAndRemoveFromSpaces");
  printf("there: %d %d %d %d %d\n", !!cid, !!make, !!lift, !!show, !!add); int c = cid(); uint64_t sp = make(c, 1, 0); int e1 = lift(c, sp, level), e2 = show(c, (__bridge CFArrayRef)@[@(sp)]), e3 = add(c, sp, (__bridge CFArrayRef)@[@(w.windowNumber)], 7); printf("space %llu level %d: %d %d %d\n", sp, level, e1, e2, e3); fflush(stdout); }
@end
int main(int n, char **v) { @autoreleasepool { [NSApplication sharedApplication]; [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory]; D *d = [D new]; [d start:atoi(v[1])]; [NSApp run]; } }
