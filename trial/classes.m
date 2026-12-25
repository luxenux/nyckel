// Which parts of the lock screen have to do with music.
#import <Foundation/Foundation.h>
#import <objc/runtime.h>
#import <dlfcn.h>
int main(void) { @autoreleasepool {
  for (NSString *f in @[@"LoginUIKit", @"LoginUICore", @"login", @"ScreenLock", @"MediaControls", @"MediaRemote"]) printf("%s %s\n", f.UTF8String, dlopen([NSString stringWithFormat:@"/System/Library/PrivateFrameworks/%@.framework/%@", f, f].UTF8String, RTLD_LAZY) ? "there" : "not there");
  unsigned n; Class *c = objc_copyClassList(&n); for (unsigned i = 0; i < n; i++) { NSString *k = @(class_getName(c[i])), *im = @(class_getImageName(c[i]) ?: ""); if (([im containsString:@"Login"] || [im containsString:@"ScreenLock"]) && [k rangeOfString:@"playing|media|music|artwork" options:NSRegularExpressionSearch | NSCaseInsensitiveSearch].length) {
    printf("%s (%s):", k.UTF8String, im.lastPathComponent.UTF8String); unsigned m; Method *v = class_copyMethodList(c[i], &m); for (unsigned j = 0; j < m; j++) printf(" %s", sel_getName(method_getName(v[j]))); printf("\n"); } }
} }
