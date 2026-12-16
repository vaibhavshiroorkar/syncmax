import 'package:material_ui/material_ui.dart';

import '../controller.dart';
import 'line_icon.dart';
import 'parts.dart';
import 'theme.dart';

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
    final text = Theme.of(context).textTheme;
    final c = MaxColors.of(context);
    return Scaffold(
      body: SafeArea(
        child: PageList(
          children: [
            const SizedBox(height: Space.xl),
            const Align(
              alignment: Alignment.centerLeft,
              child: BrandMark(size: 56),
            ),
            const SizedBox(height: Space.xl),
            Text('Welcome to Syncmax', style: text.headlineSmall),
            const SizedBox(height: Space.s),
            Text(
              'Syncmax keeps folders the same on your devices. Files go '
              'straight from device to device; no account, no cloud.',
              style: text.bodyMedium!.copyWith(color: c.inkSoft),
            ),
            const SizedBox(height: Space.xl),
            TextField(
              key: const Key('device-name'),
              controller: _name,
              decoration: const InputDecoration(
                labelText: 'Name of this device',
              ),
              onSubmitted: (_) => _go(),
            ),
            const SizedBox(height: Space.l),
            Align(
              alignment: Alignment.centerLeft,
              child: FilledButton(
                key: const Key('set-up'),
                onPressed: _go,
                child: const Text('Continue'),
              ),
            ),
            if (_error != null) ...[
              const SizedBox(height: Space.l),
              Note(danger: true, child: Text(_error!)),
            ],
          ],
        ),
      ),
    );
  }
}
