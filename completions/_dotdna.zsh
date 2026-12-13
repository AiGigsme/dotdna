#compdef dotdna
# zsh completion for dotdna — drop this file in a directory on $fpath
# (named _dotdna) and restart the shell.

_arguments -C \
  '1:command:(demo serve manager report verify watch alert-test help --help -h)' \
  '*::arg:->args'
case "$state" in
  args)
    case $words[1] in
      watch)
        _arguments \
          '--from-start[process the log from the beginning]' \
          '--budget=[default per-actor budget in USD]:usd:' \
          '--actor=[default actor name]:name:' \
          '--stop-cmd=[shell command run once on trip]:cmd:' \
          '1:log file:_files -g "*.jsonl"'
        ;;
      report|verify)
        _files -g '*.jsonl'
        ;;
    esac
    ;;
esac
