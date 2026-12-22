import XCTest
final class KeyboardSmoke: XCTestCase {
    func testNullRendererKeyboard() throws {
        continueAfterFailure = false
        XCUIDevice.shared.orientation = .landscapeLeft
        defer { XCUIDevice.shared.orientation = .portrait }
        let safari = XCUIApplication(bundleIdentifier: "com.apple.mobilesafari")
        safari.activate()
        let page = safari.webViews.firstMatch
        XCTAssertTrue(page.waitForExistence(timeout: 20))
        let marker = safari.staticTexts["Tap the input region"]
        XCTAssertTrue(marker.waitForExistence(timeout: 40))
        let canvas = safari.images["Solite test surface"]
        XCTAssertTrue(canvas.waitForExistence(timeout: 10), "Test surface missing")
        let keyboard = safari.keyboards.firstMatch
        func tap(_ x: CGFloat, _ y: CGFloat) {
            canvas.coordinate(withNormalizedOffset: CGVector(dx: x / 300, dy: y / 500)).tap()
        }
        for point in [(CGFloat(5), CGFloat(5)), (280, 55), (5, 55), (100, 150), (280, 250), (100, 350), (280, 480)] {
            tap(point.0, point.1)
            XCTAssertFalse(keyboard.exists, "Outside tap opened keyboard at \(point)")
        }
        tap(100, 55)
        XCTAssertTrue(keyboard.waitForExistence(timeout: 10), "Input tap did not open keyboard")
        safari.typeText("hi ")
        XCTAssertTrue(safari.staticTexts.containing(NSPredicate(format: "label BEGINSWITH %@", "Value: hi")).firstMatch.waitForExistence(timeout: 10), "Solite input did not receive edits")
    }
}
