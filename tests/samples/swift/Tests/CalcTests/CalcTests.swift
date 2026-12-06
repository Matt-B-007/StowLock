// SPDX-License-Identifier: GPL-3.0-or-later
import XCTest
@testable import Calc

final class CalcTests: XCTestCase {
    func testAdds() {
        XCTAssertEqual(add(2, 3), 5)
    }
}
