//! `paste!` : colle des morceaux d'identifiants pendant la compilation.
//!
//! ```ignore
//! paste! { Rect::[<everything_ left_of>](x) }   // → Rect::everything_left_of(x)
//! paste! { CursorIcon::[<Resize Horizontal>] }  // → CursorIcon::ResizeHorizontal
//! ```
//!
//! Dans un groupe `[< ... >]`, chaque morceau (identifiant, littéral, `_`) est mis bout à bout pour former un seul
//! identifiant. Un morceau suivi de `:lower` ou `:upper` est mis en minuscules ou majuscules. Le reste du code est
//! recopié tel quel (les groupes imbriqués sont parcourus). Sans dépendance (ni syn ni quote).

use proc_macro::{Delimiter, Group, Ident, Literal, Span, TokenStream, TokenTree};

#[proc_macro]
pub fn paste(entree: TokenStream) -> TokenStream {
    match transformer(entree) {
        Ok(sortie) => sortie,
        Err((message, span)) => erreur(&message, span),
    }
}

type Erreur = (String, Span);

fn transformer(entree: TokenStream) -> Result<TokenStream, Erreur> {
    let mut sortie = Vec::new();
    for jeton in entree {
        match jeton {
            TokenTree::Group(g) if g.delimiter() == Delimiter::Bracket && est_collage(&g) => {
                sortie.push(TokenTree::Ident(coller(&g)?));
            }
            TokenTree::Group(g) => {
                let mut nouveau = Group::new(g.delimiter(), transformer(g.stream())?);
                nouveau.set_span(g.span());
                sortie.push(TokenTree::Group(nouveau));
            }
            autre => sortie.push(autre),
        }
    }
    Ok(sortie.into_iter().collect())
}

/// `[< ... >]` : premier jeton `<`, dernier `>`.
fn est_collage(g: &Group) -> bool {
    let jetons: Vec<TokenTree> = g.stream().into_iter().collect();
    matches!((jetons.first(), jetons.last()), (Some(TokenTree::Punct(a)), Some(TokenTree::Punct(b)))
        if jetons.len() >= 2 && a.as_char() == '<' && b.as_char() == '>')
}

fn coller(g: &Group) -> Result<Ident, Erreur> {
    let jetons: Vec<TokenTree> = g.stream().into_iter().collect();
    let interieur = &jetons[1..jetons.len() - 1];
    let mut nom = String::new();
    let mut span = None;
    let mut i = 0;
    while i < interieur.len() {
        let morceau = match &interieur[i] {
            TokenTree::Ident(id) => {
                let t = id.to_string();
                t.strip_prefix("r#").map_or(t.clone(), str::to_owned)
            }
            TokenTree::Literal(l) => texte_litteral(l),
            TokenTree::Punct(p) if p.as_char() == '_' => "_".to_owned(),
            autre => {
                return Err((
                    format!("paste! : morceau non pris en charge « {autre} »"),
                    autre.span(),
                ));
            }
        };
        span.get_or_insert(interieur[i].span());
        i += 1;
        // Modificateur `:lower` / `:upper` juste après le morceau.
        let morceau = match (interieur.get(i), interieur.get(i + 1)) {
            (Some(TokenTree::Punct(p)), Some(TokenTree::Ident(m))) if p.as_char() == ':' => {
                i += 2;
                match m.to_string().as_str() {
                    "lower" => morceau.to_lowercase(),
                    "upper" => morceau.to_uppercase(),
                    autre => return Err((format!("paste! : modificateur inconnu « {autre} »"), m.span())),
                }
            }
            _ => morceau,
        };
        nom.push_str(&morceau);
    }
    let valide = nom.chars().next().is_some_and(|c| c == '_' || c.is_alphabetic())
        && nom.chars().all(|c| c == '_' || c.is_alphanumeric())
        && nom != "_";
    if !valide {
        return Err((
            format!("paste! : « {nom} » n'est pas un identifiant valide"),
            g.span(),
        ));
    }
    Ok(Ident::new(&nom, span.unwrap_or_else(|| g.span())))
}

/// Littéral collé : entier tel quel, chaîne sans ses guillemets.
fn texte_litteral(l: &Literal) -> String {
    let t = l.to_string();
    t.strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .map_or(t.clone(), str::to_owned)
}

fn erreur(message: &str, span: Span) -> TokenStream {
    let litteral = TokenTree::Literal(Literal::string(message));
    let mut groupe = Group::new(Delimiter::Parenthesis, litteral.into());
    groupe.set_span(span);
    let jetons: Vec<TokenTree> = vec![
        Ident::new("compile_error", span).into(),
        proc_macro::Punct::new('!', proc_macro::Spacing::Alone).into(),
        groupe.into(),
        proc_macro::Punct::new(';', proc_macro::Spacing::Alone).into(),
    ];
    jetons.into_iter().collect()
}
