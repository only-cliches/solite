#import <UIKit/UIKit.h>
#import <dispatch/dispatch.h>

extern void start_solite_mobile_fullscreen_demo(void);
extern void solite_mobile_install_viewport_reporter(void);

int main(int argc, char *argv[]) {
    @autoreleasepool {
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC),
                       dispatch_get_main_queue(), ^{
            solite_mobile_install_viewport_reporter();
        });
        start_solite_mobile_fullscreen_demo();
    }
}
