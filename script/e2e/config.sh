# What the macos-vm-e2e kit (script/e2e/kit/) needs of Waterway, for script/e2e/run in the VM and
# script/vm/e2e on the Mac.
app_name=Waterway
project=waterway # its folder in the VM, ~/waterway, and its files there (~/e2e-waterway.*)
app_bundle=target/release/bundle.noindex/Waterway.app
build_command=script/bundle
log_prefix='[waterway]' # the app's debug log lines (crate::debug_log), its input lines too
# Not copied into the VM: the builds (the app is copied in on its own), the operator's mail, and
# the proof of concept in Rune.
sync_exclude=(/target /references /ios/target /rune-poc)
