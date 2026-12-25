// click X Y | move X Y | drag X Y X2 Y2
#include <ApplicationServices/ApplicationServices.h>
#include <string.h>
#include <unistd.h>
static int nap = 90000;
static void ev(CGEventType t, CGPoint p) { CGEventRef e = CGEventCreateMouseEvent(NULL, t, p, kCGMouseButtonLeft); CGEventPost(kCGHIDEventTap, e); CFRelease(e); usleep(nap); }
int main(int n, char **v) { CGPoint p = CGPointMake(atof(v[2]), atof(v[3])); ev(kCGEventMouseMoved, p); if (!strcmp(v[1], "click")) { ev(kCGEventLeftMouseDown, p); ev(kCGEventLeftMouseUp, p); }
  if (!strcmp(v[1], "flick")) nap = 8000;
  if (!strcmp(v[1], "drag") || !strcmp(v[1], "flick")) { CGPoint q = CGPointMake(atof(v[4]), atof(v[5])); ev(kCGEventLeftMouseDown, p); for (int i = 1; i <= 8; i++) ev(kCGEventLeftMouseDragged, CGPointMake(p.x + (q.x - p.x) * i / 8, p.y + (q.y - p.y) * i / 8)); ev(kCGEventLeftMouseUp, q); } }
