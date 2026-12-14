import FileProvider
import UniformTypeIdentifiers

final class SpikeItem: NSObject, NSFileProviderItem {
    static let root = SpikeItem(identifier: .rootContainer, filename: "Syncmax", isFolder: true)

    let itemIdentifier: NSFileProviderItemIdentifier
    let filename: String
    private let isFolder: Bool

    init(identifier: NSFileProviderItemIdentifier, filename: String, isFolder: Bool) {
        self.itemIdentifier = identifier
        self.filename = filename
        self.isFolder = isFolder
    }

    var parentItemIdentifier: NSFileProviderItemIdentifier { .rootContainer }
    var contentType: UTType { isFolder ? .folder : .data }
    var capabilities: NSFileProviderItemCapabilities {
        [.allowsReading, .allowsWriting, .allowsDeleting, .allowsAddingSubItems, .allowsContentEnumerating]
    }
    var itemVersion: NSFileProviderItemVersion {
        NSFileProviderItemVersion(contentVersion: Data([1]), metadataVersion: Data([1]))
    }
}

/// Enumerates an empty folder: the spike holds no items.
final class SpikeEnumerator: NSObject, NSFileProviderEnumerator {
    private let anchor = NSFileProviderSyncAnchor(Data([0]))

    func invalidate() {}

    func enumerateItems(for observer: NSFileProviderEnumerationObserver, startingAt page: NSFileProviderPage) {
        observer.finishEnumerating(upTo: nil)
    }

    func enumerateChanges(for observer: NSFileProviderChangeObserver, from anchor: NSFileProviderSyncAnchor) {
        observer.finishEnumeratingChanges(upTo: self.anchor, moreComing: false)
    }

    func currentSyncAnchor(completionHandler: @escaping (NSFileProviderSyncAnchor?) -> Void) {
        completionHandler(anchor)
    }
}
