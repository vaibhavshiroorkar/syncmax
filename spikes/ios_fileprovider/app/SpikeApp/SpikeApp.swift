import SwiftUI

// Host app. A File Provider extension ships inside an app; this one only
// exists so the build packages the extension the way a release would.
@main
struct SpikeApp: App {
    var body: some Scene {
        WindowGroup {
            Text("Syncmax spike M1 (e)")
        }
    }
}
