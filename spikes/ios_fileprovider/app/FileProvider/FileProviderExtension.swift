import FileProvider
import os

// Minimal replicated File Provider extension. It does not sync anything: it
// exists to prove the Rust core links into an extension binary, and to call
// it from the place the real app will (a new or changed file to upload).
final class FileProviderExtension: NSObject, NSFileProviderReplicatedExtension {
    private let log = Logger(subsystem: "dev.syncmax.spike", category: "fileprovider")

    required init(domain: NSFileProviderDomain) {
        super.init()
    }

    func invalidate() {}

    func item(
        for identifier: NSFileProviderItemIdentifier, request: NSFileProviderRequest,
        completionHandler: @escaping (NSFileProviderItem?, Error?) -> Void
    ) -> Progress {
        if identifier == .rootContainer {
            completionHandler(SpikeItem.root, nil)
        } else {
            completionHandler(nil, NSFileProviderError(.noSuchItem))
        }
        return Progress()
    }

    func fetchContents(
        for itemIdentifier: NSFileProviderItemIdentifier,
        version requestedVersion: NSFileProviderItemVersion?, request: NSFileProviderRequest,
        completionHandler: @escaping (URL?, NSFileProviderItem?, Error?) -> Void
    ) -> Progress {
        completionHandler(nil, nil, NSFileProviderError(.noSuchItem))
        return Progress()
    }

    func createItem(
        basedOn itemTemplate: NSFileProviderItem, fields: NSFileProviderItemFields,
        contents url: URL?, options: NSFileProviderCreateItemOptions = [],
        request: NSFileProviderRequest,
        completionHandler: @escaping (NSFileProviderItem?, NSFileProviderItemFields, Bool, Error?) ->
            Void
    ) -> Progress {
        if let url {
            chunk(url)
        }
        let item = SpikeItem(
            identifier: NSFileProviderItemIdentifier(UUID().uuidString),
            filename: itemTemplate.filename,
            isFolder: itemTemplate.contentType == .folder)
        completionHandler(item, [], false, nil)
        return Progress()
    }

    func modifyItem(
        _ item: NSFileProviderItem, baseVersion version: NSFileProviderItemVersion,
        changedFields: NSFileProviderItemFields, contents newContents: URL?,
        options: NSFileProviderModifyItemOptions = [], request: NSFileProviderRequest,
        completionHandler: @escaping (NSFileProviderItem?, NSFileProviderItemFields, Bool, Error?) ->
            Void
    ) -> Progress {
        if let newContents {
            chunk(newContents)
        }
        completionHandler(item, [], false, nil)
        return Progress()
    }

    func deleteItem(
        identifier: NSFileProviderItemIdentifier, baseVersion version: NSFileProviderItemVersion,
        options: NSFileProviderDeleteItemOptions = [], request: NSFileProviderRequest,
        completionHandler: @escaping (Error?) -> Void
    ) -> Progress {
        completionHandler(nil)
        return Progress()
    }

    func enumerator(
        for containerItemIdentifier: NSFileProviderItemIdentifier, request: NSFileProviderRequest
    ) throws -> NSFileProviderEnumerator {
        SpikeEnumerator()
    }

    /// Hands the file to the Rust core and logs what it cost in memory.
    private func chunk(_ url: URL) {
        let result = url.withUnsafeFileSystemRepresentation { spike_chunk_file($0) }
        let peak = spike_footprint_peak()
        log.info(
            "chunked status=\(result.status) bytes=\(result.bytes) chunks=\(result.chunks) peak_footprint=\(peak)"
        )
    }
}
