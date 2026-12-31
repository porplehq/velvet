import 'package:flutter/material.dart';

import '../scope.dart';

/// The help line of the setup code field, as the web's.
const codeHelp =
    'On your signed-in device, open Settings → Account and devices → '
    'Set up another device. Then paste the code here.';

/// The text field flags for a secret that is pasted or typed (a key, a setup
/// code): no autocorrect, suggestions or capitals, so the keyboard learns
/// nothing from it.
const secretFieldKeyboard = TextInputType.visiblePassword;

/// Set up with a code: scan its QR code (the scanned text goes to
/// [onScanned], whatever it is: the sign-in reads it) or paste it into
/// [controller]'s multiline field. Holds a secret: never log the text.
class CodeEntry extends StatelessWidget {
  const CodeEntry({
    super.key,
    required this.controller,
    required this.enabled,
    required this.onScanned,
    this.onChanged,
  });

  final TextEditingController controller;
  final bool enabled;
  final ValueChanged<String> onScanned;
  final ValueChanged<String>? onChanged;

  Future<void> _scan(BuildContext context) async {
    final scanned = await VelvetScope.of(context).io.scanQr(context);
    if (scanned == null || scanned.trim().isEmpty) return;
    onScanned(scanned);
  }

  @override
  Widget build(BuildContext context) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        Align(
          alignment: Alignment.centerLeft,
          child: OutlinedButton.icon(
            onPressed: enabled ? () => _scan(context) : null,
            icon: const Icon(Icons.qr_code_scanner),
            label: const Text('Scan a QR code'),
          ),
        ),
        const SizedBox(height: 16),
        TextField(
          key: const ValueKey('code-field'),
          controller: controller,
          enabled: enabled,
          onChanged: onChanged,
          minLines: 2,
          maxLines: 5,
          keyboardType: secretFieldKeyboard,
          autocorrect: false,
          enableSuggestions: false,
          textCapitalization: TextCapitalization.none,
          style: const TextStyle(fontFamily: 'monospace', fontSize: 12),
          decoration: const InputDecoration(
            labelText: 'Code',
            helperText: codeHelp,
            helperMaxLines: 3,
            border: OutlineInputBorder(),
          ),
        ),
      ],
    );
  }
}
