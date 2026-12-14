import 'package:material_ui/material_ui.dart';

import '../controller.dart';

/// First run: name this device.
class SetupPage extends StatefulWidget {
  const SetupPage({super.key, required this.c, required this.suggested});

  final AppController c;
  final String suggested;

  @override
  State<SetupPage> createState() => _SetupPageState();
}

class _SetupPageState extends State<SetupPage> {
  late final _name = TextEditingController(text: widget.suggested);
  String? _error;

  Future<void> _go() async {
    final name = _name.text.trim();
    if (name.isEmpty) return;
    try {
      await widget.c.setUp(name);
    } catch (e) {
      setState(() => _error = '$e');
    }
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(title: const Text('Welcome to Syncmax')),
      body: Padding(
        padding: const EdgeInsets.all(16),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            const Text(
              'Syncmax keeps folders the same on your devices. Files go '
              'straight from device to device; no account, no cloud.',
            ),
            const SizedBox(height: 16),
            TextField(
              key: const Key('device-name'),
              controller: _name,
              decoration: const InputDecoration(
                labelText: 'Name of this device',
              ),
              onSubmitted: (_) => _go(),
            ),
            const SizedBox(height: 16),
            FilledButton(
              key: const Key('set-up'),
              onPressed: _go,
              child: const Text('Continue'),
            ),
            if (_error != null) Text(_error!),
          ],
        ),
      ),
    );
  }
}
