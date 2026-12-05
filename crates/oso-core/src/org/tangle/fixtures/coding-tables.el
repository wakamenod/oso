;;; coding-tables.el --- every code point a coding writes, and its bytes  -*- lexical-binding: t -*-
;;
;; For development only, not CI. Writes, for the coding named first, one line per code point
;; Emacs can encode: the code point in hex, a tab, then its bytes in hex, to the file named
;; second. Run it with HOME set to an empty directory, as in fixtures/README.md:
;;
;;   emacs -Q --batch -l coding-tables.el euc-jp-unix "$DIR/euc-jp.tsv"
;;
;; `differential_tests' reads the tables from OSO_CODING_TABLES. They are not committed.

(let* ((coding (intern (car command-line-args-left)))
       (out (cadr command-line-args-left)))
  (setq command-line-args-left nil)
  (with-temp-file out
    (let ((cp 0))
      (while (<= cp #x10FFFF)
        (unless (and (>= cp #xD800) (<= cp #xDFFF))
          (let ((s (char-to-string cp)))
            (unless (unencodable-char-position 0 1 coding nil s)
              (insert (format "%X\t%s\n" cp
                              (mapconcat (lambda (b) (format "%02X" b))
                                         (encode-coding-string s coding t) ""))))))
        (setq cp (1+ cp))))))
